//! The supervisor process (`wsv wsvd`, from its copy `bin/wsvd[.exe]`).
//!
//! Threads: one accepts connections and serves each on a thread of its
//! own; one checks the services on a timer, restarts the ones that went
//! down and sends updates to subscribers. The state is behind one lock;
//! a restart runs without it (it takes seconds), marked as under way so a
//! client's hold waits for it.

use super::policy::{Keeper, MAX_RESTARTS, Step};
use super::protocol::{self, Reply, Request};
use super::{Event, Info, Level, Update, Watch, endpoint, log_file};
use crate::config::Config;
use crate::platform::{IpcListener, IpcStream};
use crate::service::watchdog::{Log, iso8601};
use crate::service::{self, Reporter, ServiceKind, State as RunState};
use crate::settings::{Settings, SupervisorSettings};
use std::collections::VecDeque;
use std::io::{BufReader, Write};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime};

/// How often the services are checked: while someone listens, and not.
const TICK_WATCHED: Duration = Duration::from_secs(1);
const TICK_IDLE: Duration = Duration::from_secs(2);
/// Events kept for clients (the log has them all).
const MAX_EVENTS: usize = 50;

const N: usize = ServiceKind::COUNT;

struct State {
    keepers: [Keeper; N],
    /// Clients working on each service right now.
    holds: [u32; N],
    /// A restart of each is under way.
    restarting: [bool; N],
    events: VecDeque<Event>,
    settings: SupervisorSettings,
    subscribers: Vec<Sender<Arc<str>>>,
}

struct Shared {
    state: Mutex<State>,
    /// Signalled when a restart ends (holds wait for it).
    restarted: Condvar,
    log: Log,
    started: SystemTime,
    started_at: Instant,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Record something for the log and for clients.
    fn event(&self, st: &mut State, service: Option<ServiceKind>, level: Level, message: String) {
        let tag = match level {
            Level::Info => "INFO",
            Level::Warn => "WARN",
            Level::Error => "ERROR",
        };
        self.log.write(tag, &message);
        st.events.push_back(Event {
            at: iso8601(SystemTime::now()),
            service,
            level,
            message,
        });
        while st.events.len() > MAX_EVENTS {
            st.events.pop_front();
        }
    }

    fn info(&self, st: &State) -> Info {
        let now = Instant::now();
        Info {
            pid: std::process::id(),
            version: crate::VERSION.to_owned(),
            exe: std::env::current_exe().ok(),
            started: iso8601(self.started),
            uptime_secs: self.started_at.elapsed().as_secs(),
            restart_crashed: st.settings.restart_crashed,
            services: ServiceKind::ALL
                .iter()
                .map(|&k| {
                    let keeper = &st.keepers[k as usize];
                    Watch {
                        service: k,
                        wanted: keeper.wanted,
                        held: st.holds[k as usize] > 0,
                        gave_up: keeper.gave_up,
                        restarts: u32::try_from(keeper.recent_restarts(now)).unwrap_or(u32::MAX),
                    }
                })
                .collect(),
            events: st.events.iter().cloned().collect(),
        }
    }
}

/// Run the supervisor until asked to stop. Returns the exit code: 0 also
/// when another supervisor already runs for this data folder.
pub fn run() -> i32 {
    let cfg = Config::load();
    let log = Log::open(&log_file(&cfg));
    let listener = match IpcListener::bind(&endpoint(&cfg)) {
        Ok(l) => l,
        Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
            log.write("INFO", "Another supervisor already runs; exiting.");
            return 0;
        }
        Err(e) => {
            log.write(
                "ERROR",
                &format!("Could not open the supervisor's channel: {e}"),
            );
            return 1;
        }
    };
    let shared = Arc::new(Shared {
        state: Mutex::new(State {
            keepers: Default::default(),
            holds: [0; N],
            restarting: [false; N],
            events: VecDeque::new(),
            settings: Settings::load(&cfg).supervisor,
            subscribers: Vec::new(),
        }),
        restarted: Condvar::new(),
        log,
        started: SystemTime::now(),
        started_at: Instant::now(),
    });
    adopt(&shared, &cfg);

    let ticker = Arc::clone(&shared);
    std::thread::spawn(move || tick_loop(&ticker));
    loop {
        match listener.accept() {
            Ok(stream) => {
                let s = Arc::clone(&shared);
                std::thread::spawn(move || serve(&s, stream));
            }
            Err(e) => {
                shared
                    .log
                    .write("ERROR", &format!("Accepting a client failed: {e}"));
                std::thread::sleep(Duration::from_millis(200));
            }
        }
    }
}

/// Keep what runs now: the supervisor may start long after the services.
fn adopt(shared: &Shared, cfg: &Config) {
    let kinds = service::default_set(cfg, &ServiceKind::ALL);
    let running: Vec<ServiceKind> = service::status_of(cfg, &kinds)
        .map(|list| {
            list.into_iter()
                .filter(|s| s.state != RunState::Stopped)
                .map(|s| s.service)
                .collect()
        })
        .unwrap_or_default();
    let mut st = shared.lock();
    for &k in &running {
        st.keepers[k as usize].want(true);
    }
    let names = if running.is_empty() {
        "nothing runs yet".to_owned()
    } else {
        format!(
            "keeping {} running",
            running
                .iter()
                .map(|k| k.id())
                .collect::<Vec<_>>()
                .join(", ")
        )
    };
    let restart = if st.settings.restart_crashed {
        ""
    } else {
        " (restarting is off: it only reports)"
    };
    let msg = format!(
        "wsvd {} started (PID {}): {names}{restart}.",
        crate::VERSION,
        std::process::id()
    );
    shared.event(&mut st, None, Level::Info, msg);
}

fn tick_loop(shared: &Shared) {
    loop {
        let watched = !shared.lock().subscribers.is_empty();
        std::thread::sleep(if watched { TICK_WATCHED } else { TICK_IDLE });
        tick(shared);
    }
}

/// Check the services, restart what went down, update subscribers.
fn tick(shared: &Shared) {
    // Picks up .env changes (PHP_WORKERS, paths) for checks and restarts.
    let cfg = Config::load();
    let (kept, watched) = {
        let st = shared.lock();
        let kept: Vec<ServiceKind> = ServiceKind::START_ORDER
            .into_iter()
            .filter(|&k| {
                let keeper = &st.keepers[k as usize];
                keeper.wanted && !keeper.gave_up
            })
            .collect();
        (kept, !st.subscribers.is_empty())
    };
    if kept.is_empty() && !watched {
        return;
    }
    let kinds: Vec<ServiceKind> = if watched {
        ServiceKind::ALL.to_vec()
    } else {
        kept.clone()
    };
    let Ok(mut statuses) = service::status_of(&cfg, &kinds) else {
        return;
    };
    let mut restarted = false;
    for &kind in &kept {
        let Some(status) = statuses.iter().find(|s| s.service == kind) else {
            continue;
        };
        let up = status.state != RunState::Stopped;
        let installed = status.installed;
        if keep(shared, &cfg, kind, up, installed) {
            restarted = true;
        }
    }
    if !watched {
        return;
    }
    if restarted && let Ok(fresh) = service::status_of(&cfg, &kinds) {
        statuses = fresh;
    }
    let mut st = shared.lock();
    let update = Update {
        services: statuses,
        supervisor: shared.info(&st),
    };
    if let Ok(line) = protocol::update_line(&update) {
        let line: Arc<str> = line.into();
        st.subscribers
            .retain(|tx| tx.send(Arc::clone(&line)).is_ok());
    }
}

/// Decide about one kept service; restart it if it's time. Returns whether
/// a restart was tried.
fn keep(shared: &Shared, cfg: &Config, kind: ServiceKind, up: bool, installed: bool) -> bool {
    let name = kind.display_name();
    let i = kind as usize;
    let attempt = {
        let mut st = shared.lock();
        if st.holds[i] > 0 {
            st.keepers[i].pause();
            return false;
        }
        if !installed && !up {
            st.keepers[i].want(false);
            let msg = format!("{name} is no longer installed; it is no longer kept running.");
            shared.event(&mut st, Some(kind), Level::Warn, msg);
            return false;
        }
        let restart = st.settings.restart_crashed;
        match st.keepers[i].observe(Instant::now(), up, restart) {
            Step::Idle | Step::Wait => return false,
            Step::Dropped => {
                let msg = format!(
                    "{name} stopped unexpectedly. Restarting is off in the settings, so it stays down: wsv stack start {}",
                    kind.id()
                );
                shared.event(&mut st, Some(kind), Level::Warn, msg);
                return false;
            }
            Step::GiveUp => {
                let msg = format!(
                    "{name} keeps stopping: gave up after {MAX_RESTARTS} restarts in 10 minutes. Start it again to retry: wsv stack start {}",
                    kind.id()
                );
                shared.event(&mut st, Some(kind), Level::Error, msg);
                return false;
            }
            Step::Restart(n) => {
                st.restarting[i] = true;
                let msg = if n == 1 {
                    format!("{name} stopped unexpectedly; restarting it.")
                } else {
                    format!("{name} is down again; restarting it (attempt {n} of {MAX_RESTARTS}).")
                };
                shared.event(&mut st, Some(kind), Level::Warn, msg);
                n
            }
        }
    };
    let reporter = LogReporter(&shared.log);
    let result = service::get(kind, cfg).start(&reporter);
    let mut st = shared.lock();
    st.restarting[i] = false;
    match result {
        Ok(o) => {
            let first = o.message.lines().next().unwrap_or_default().to_owned();
            let msg = format!("{name} restarted: {first}");
            shared.event(&mut st, Some(kind), Level::Info, msg);
        }
        Err(e) => {
            let hint = e.hint.map(|h| format!(" ({h})")).unwrap_or_default();
            let msg = format!(
                "{name} failed to restart (attempt {attempt} of {MAX_RESTARTS}): {}{hint}",
                e.message
            );
            shared.event(&mut st, Some(kind), Level::Error, msg);
        }
    }
    drop(st);
    shared.restarted.notify_all();
    true
}

/// A restart's steps and warnings go to the supervisor's log.
struct LogReporter<'a>(&'a Log);

impl Reporter for LogReporter<'_> {
    fn step(&self, message: &str) {
        self.0.write("INFO", message);
    }

    fn warn(&self, message: &str) {
        self.0.write("WARN", message);
    }
}

/// Serve one client until it closes the connection.
fn serve(shared: &Shared, stream: IpcStream) {
    let mut reader = BufReader::new(&stream);
    loop {
        let req = match protocol::recv::<Request>(&mut reader) {
            Ok(Some(req)) => req,
            Ok(None) => return,
            Err(e) => {
                let _ = protocol::send(&stream, &Reply::error(e.to_string()));
                return;
            }
        };
        match req {
            Request::Hello => {
                let info = shared.info(&shared.lock());
                if protocol::send(&stream, &Reply::with_info(info)).is_err() {
                    return;
                }
            }
            Request::Want { services, running } => {
                let mut st = shared.lock();
                for &k in &services {
                    let keeper = &st.keepers[k as usize];
                    // Kept again after giving up is news too.
                    let was = keeper.wanted && !keeper.gave_up;
                    st.keepers[k as usize].want(running);
                    if was != running {
                        let msg = if running {
                            format!(
                                "{} started by a client; keeping it running.",
                                k.display_name()
                            )
                        } else {
                            format!("{} stopped by a client; no longer kept.", k.display_name())
                        };
                        shared.event(&mut st, Some(k), Level::Info, msg);
                    }
                }
                drop(st);
                if protocol::send(&stream, &Reply::ok()).is_err() {
                    return;
                }
            }
            Request::Hold { services } => {
                hold(shared, &stream, &mut reader, &services);
                return;
            }
            Request::Subscribe => {
                let (tx, rx) = mpsc::channel();
                shared.lock().subscribers.push(tx);
                if protocol::send(&stream, &Reply::ok()).is_err() {
                    return;
                }
                feed(&stream, &rx);
                return;
            }
            Request::Reload => {
                let settings = Settings::load(&Config::load()).supervisor;
                let mut st = shared.lock();
                if st.settings != settings {
                    let msg = format!(
                        "Settings changed: restarting services that stop is {}.",
                        if settings.restart_crashed {
                            "on"
                        } else {
                            "off"
                        }
                    );
                    st.settings = settings;
                    shared.event(&mut st, None, Level::Info, msg);
                }
                drop(st);
                if protocol::send(&stream, &Reply::ok()).is_err() {
                    return;
                }
            }
            Request::Shutdown => {
                {
                    let mut st = shared.lock();
                    let msg = "wsvd stopped by a client; the services keep running.".to_owned();
                    shared.event(&mut st, None, Level::Info, msg);
                }
                let _ = protocol::send(&stream, &Reply::ok());
                std::process::exit(0);
            }
        }
    }
}

/// Hold services until the client sends a line or goes away. The reply
/// waits for a restart of theirs that is under way.
fn hold(
    shared: &Shared,
    stream: &IpcStream,
    reader: &mut BufReader<&IpcStream>,
    services: &[ServiceKind],
) {
    let mut st = shared.lock();
    while services.iter().any(|&k| st.restarting[k as usize]) {
        st = shared.restarted.wait(st).unwrap_or_else(|e| e.into_inner());
    }
    for &k in services {
        st.holds[k as usize] += 1;
    }
    drop(st);
    if protocol::send(stream, &Reply::ok()).is_ok() {
        // Any line, the end, or a broken connection ends the hold.
        let _ = protocol::read_line(reader);
    }
    let mut st = shared.lock();
    for &k in services {
        let i = k as usize;
        st.holds[i] = st.holds[i].saturating_sub(1);
        st.keepers[i].pause();
    }
}

/// Send updates to a subscriber until it goes away.
fn feed(mut stream: &IpcStream, rx: &Receiver<Arc<str>>) {
    while let Ok(line) = rx.recv() {
        if stream
            .write_all(line.as_bytes())
            .and_then(|()| stream.flush())
            .is_err()
        {
            return;
        }
    }
}
