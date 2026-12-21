//! The PHP FastCGI watchdog, run as `wsv php-watchdog ...` in the background.
//! Ported from `src/utils/php-watchdog.js`:
//!
//! - starts one php-cgi worker per port (php-cgi on Windows serves one
//!   request at a time, so a pool serves requests concurrently);
//! - restarts a worker that exits, up to 10 times in a row (2 s apart);
//!   a worker that ran for a minute counts as stable and resets its counter;
//! - exits when every worker has given up.
//!
//! New in the Rust version: the workers live in a job object that is closed
//! when the watchdog exits, so killing the watchdog also stops its workers.

use crate::platform::{self, KillOnCloseJob};
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU16, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const MAX_RESTART_ATTEMPTS: u32 = 10;
const RESTART_DELAY: Duration = Duration::from_secs(2);
const STABLE_PERIOD: Duration = Duration::from_secs(60);
const MAX_LOG_BYTES: u64 = 5 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq)]
pub struct WatchdogArgs {
    pub php_cgi: PathBuf,
    pub host: Ipv4Addr,
    pub base_port: u16,
    pub workers: u16,
    pub log_file: PathBuf,
}

/// An append-only log file that never grows past 5 MB (one previous file
/// is kept). Also the supervisor's.
pub(crate) struct Log(Mutex<Option<File>>);

impl Log {
    pub(crate) fn open(path: &Path) -> Self {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        // Keep one previous log; never let it grow without bound.
        if std::fs::metadata(path).is_ok_and(|m| m.len() > MAX_LOG_BYTES) {
            let _ = std::fs::rename(path, path.with_extension("log.1"));
        }
        let file = OpenOptions::new().create(true).append(true).open(path).ok();
        Self(Mutex::new(file))
    }

    pub(crate) fn write(&self, level: &str, msg: &str) {
        if let Ok(mut guard) = self.0.lock()
            && let Some(f) = guard.as_mut()
        {
            let _ = writeln!(f, "[{}] [{level}] {msg}", iso8601(SystemTime::now()));
        }
    }
}

/// Run the watchdog until every worker has failed. Returns the exit code.
pub fn run(args: &WatchdogArgs) -> i32 {
    let log = Log::open(&args.log_file);
    log.write(
        "INFO",
        &format!(
            "PHP Watchdog starting ({} worker(s) from port {})...",
            args.workers, args.base_port
        ),
    );
    let job = match KillOnCloseJob::new() {
        Ok(job) => Some(job),
        Err(e) => {
            log.write(
                "WARN",
                &format!("No job object, workers may outlive the watchdog: {e}"),
            );
            None
        }
    };
    let failed = AtomicU16::new(0);
    std::thread::scope(|s| {
        for i in 0..args.workers {
            let port = args.base_port + i;
            let (log, job, failed) = (&log, job.as_ref(), &failed);
            s.spawn(move || run_worker(args, port, log, job, failed));
        }
    });
    log.write("ERROR", "All php-cgi workers failed. Watchdog exiting.");
    1
}

fn run_worker(
    args: &WatchdogArgs,
    port: u16,
    log: &Log,
    job: Option<&KillOnCloseJob>,
    failed: &AtomicU16,
) {
    let bind = format!("{}:{port}", args.host);
    let mut attempts = 0u32;
    loop {
        log.write("INFO", &format!("Starting php-cgi on {bind}"));
        let spawned = platform::hide_window(
            Command::new(&args.php_cgi)
                .args(["-b", &bind])
                // php-cgi exits after 500 requests by default; that is not a crash.
                .env("PHP_FCGI_MAX_REQUESTS", "0")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null()),
        )
        .spawn();
        match spawned {
            Ok(mut child) => {
                if let Some(job) = job
                    && let Err(e) = job.assign(&child)
                {
                    log.write("WARN", &format!("php-cgi ({bind}) not in job object: {e}"));
                }
                log.write(
                    "INFO",
                    &format!("php-cgi ({bind}) started with PID {}", child.id()),
                );
                let started = Instant::now();
                let status = child.wait();
                if started.elapsed() >= STABLE_PERIOD && attempts > 0 {
                    log.write(
                        "INFO",
                        &format!("php-cgi ({bind}) was stable, resetting restart counter"),
                    );
                    attempts = 0;
                }
                match status {
                    Ok(st) => log.write("WARN", &format!("php-cgi ({bind}) exited - {st}")),
                    Err(e) => log.write("WARN", &format!("php-cgi ({bind}) wait failed: {e}")),
                }
            }
            Err(e) => log.write("ERROR", &format!("php-cgi ({bind}) spawn error: {e}")),
        }

        attempts += 1;
        if attempts > MAX_RESTART_ATTEMPTS {
            log.write(
                "ERROR",
                &format!(
                    "php-cgi on port {port}: max restart attempts ({MAX_RESTART_ATTEMPTS}) reached, giving up."
                ),
            );
            failed.fetch_add(1, Ordering::SeqCst);
            return;
        }
        log.write(
            "INFO",
            &format!(
                "Restarting php-cgi on port {port} (attempt #{attempts}) in {}ms",
                RESTART_DELAY.as_millis()
            ),
        );
        std::thread::sleep(RESTART_DELAY);
    }
}

/// UTC timestamp like `2026-11-21T10:04:05.123Z`.
pub fn iso8601(t: SystemTime) -> String {
    let d = t.duration_since(UNIX_EPOCH).unwrap_or_default();
    let secs = d.as_secs();
    let (days, sod) = ((secs / 86_400) as i64, secs % 86_400);
    let (year, month, day) = crate::fsutil::civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        sod / 3600,
        sod % 3600 / 60,
        sod % 60,
        d.subsec_millis()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_time() {
        assert_eq!(iso8601(UNIX_EPOCH), "1970-01-01T00:00:00.000Z");
        assert_eq!(
            iso8601(UNIX_EPOCH + Duration::from_millis(1_700_000_000_123)),
            "2023-11-14T22:13:20.123Z"
        );
        assert_eq!(
            iso8601(UNIX_EPOCH + Duration::from_secs(951_782_400)),
            "2000-02-29T00:00:00.000Z"
        );
    }
}
