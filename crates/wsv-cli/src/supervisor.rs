//! `wsv supervisor status|start|stop|restart|enable|disable|config`

use crate::cli::SupervisorCommand;
use crate::output::{BOLD, DIM, GREEN, Out, RED, YELLOW, format_uptime};
use anstream::{eprintln, println};
use serde::Serialize;
use std::process::ExitCode;
use wsv_core::settings::{Settings, SupervisorSettings};
use wsv_core::supervisor::{self, Info, Level, StartOutcome};
use wsv_core::{Config, Error, ServiceKind};

/// `status` exit code when wsvd isn't running (as `stack status`).
const EXIT_NOT_RUNNING: u8 = 3;
/// Events `status` shows (`-v`: all it keeps).
const RECENT: usize = 8;

#[derive(Serialize)]
struct Report<'a> {
    ok: bool,
    running: bool,
    settings: &'a SupervisorSettings,
    #[serde(skip_serializing_if = "Option::is_none")]
    supervisor: Option<&'a Info>,
    /// What this command did: "started", "already_running", "stopped",
    /// "not_running", "restarted", "saved".
    #[serde(skip_serializing_if = "Option::is_none")]
    action: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<&'a Error>,
}

pub fn run(cmd: SupervisorCommand, cfg: &Config, out: Out) -> ExitCode {
    match cmd {
        SupervisorCommand::Status => status(cfg, out),
        SupervisorCommand::Start => start(cfg, out),
        SupervisorCommand::Stop => stop(cfg, out),
        SupervisorCommand::Restart => restart(cfg, out),
        SupervisorCommand::Enable => set_auto(cfg, out, true),
        SupervisorCommand::Disable => set_auto(cfg, out, false),
        SupervisorCommand::Config {
            auto_start,
            restart_crashed,
        } => config(cfg, out, auto_start.as_deref(), restart_crashed.as_deref()),
    }
}

fn report(
    out: Out,
    settings: &SupervisorSettings,
    info: Option<&Info>,
    action: Option<&'static str>,
) {
    out.print_json(&Report {
        ok: true,
        running: info.is_some(),
        settings,
        supervisor: info,
        action,
        error: None,
    });
}

fn fail(cfg: &Config, out: Out, e: &Error) -> ExitCode {
    let settings = Settings::load(cfg).supervisor;
    out.print_json(&Report {
        ok: false,
        running: supervisor::info(cfg).is_some(),
        settings: &settings,
        supervisor: None,
        action: None,
        error: Some(e),
    });
    out.error("", e);
    ExitCode::FAILURE
}

fn status(cfg: &Config, out: Out) -> ExitCode {
    let settings = Settings::load(cfg).supervisor;
    let info = supervisor::info(cfg);
    report(out, &settings, info.as_ref(), None);
    if out.human() {
        print_status(cfg, &settings, info.as_ref(), out.verbose);
    }
    if info.is_some() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(EXIT_NOT_RUNNING)
    }
}

fn on_off(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}

fn print_status(cfg: &Config, settings: &SupervisorSettings, info: Option<&Info>, verbose: bool) {
    let row = |k: &str, v: String| println!("    {DIM}{k:<12}{DIM:#} {v}");
    let Some(info) = info else {
        println!("{RED}○{RED:#} {BOLD}wsvd{BOLD:#}  {RED}stopped{RED:#}");
        row("auto-start", on_off(settings.auto_start).into());
        row("restart", on_off(settings.restart_crashed).into());
        let how = if settings.auto_start {
            "it starts with `wsv stack start` and wsv-gui, or now: wsv supervisor start"
        } else {
            "start it: wsv supervisor start (or always: wsv supervisor enable)"
        };
        println!("    {DIM}{how}{DIM:#}");
        return;
    };
    let old = if info.version == wsv_core::VERSION {
        String::new()
    } else {
        format!(
            "  {YELLOW}runs v{} (this is v{}): wsv supervisor restart{YELLOW:#}",
            info.version,
            wsv_core::VERSION
        )
    };
    println!(
        "{GREEN}●{GREEN:#} {BOLD}wsvd{BOLD:#}  {GREEN}running{GREEN:#}  {DIM}pid {}  up {}{DIM:#}{old}",
        info.pid,
        format_uptime(info.uptime_secs)
    );
    let kept = info.kept();
    row(
        "keeps",
        if kept.is_empty() {
            "nothing (start a service to keep it running)".into()
        } else {
            ids(&kept)
        },
    );
    for w in info.services.iter().filter(|w| w.gave_up) {
        println!(
            "    {YELLOW}!{YELLOW:#} {} kept stopping; wsvd gave up restarting it. Retry: wsv stack start {}",
            w.service.display_name(),
            w.service.id()
        );
    }
    let restarted: Vec<String> = info
        .services
        .iter()
        .filter(|w| w.restarts > 0)
        .map(|w| format!("{} {}×", w.service.id(), w.restarts))
        .collect();
    if !restarted.is_empty() {
        row(
            "restarts",
            format!("{} (last 10 minutes)", restarted.join(", ")),
        );
    }
    row("auto-start", on_off(settings.auto_start).into());
    row(
        "restart",
        if info.restart_crashed {
            "on: services that stop are restarted".into()
        } else {
            "off: services that stop are only reported".into()
        },
    );
    if verbose {
        if let Some(exe) = &info.exe {
            row("exe", exe.display().to_string());
        }
        row("log", supervisor::log_file(cfg).display().to_string());
        row("channel", supervisor::endpoint(cfg));
    }
    let shown = if verbose { info.events.len() } else { RECENT };
    let events = &info.events[info.events.len().saturating_sub(shown)..];
    if !events.is_empty() {
        println!("    {DIM}recent{DIM:#}");
        for e in events {
            let when = wsv_core::fsutil::parse_utc(&e.at)
                .map(wsv_core::fsutil::local_datetime)
                .unwrap_or_else(|| e.at.clone());
            let style = match e.level {
                Level::Info => DIM,
                Level::Warn => YELLOW,
                Level::Error => RED,
            };
            println!("      {DIM}{when}{DIM:#}  {style}{}{style:#}", e.message);
        }
    }
}

fn ids(kinds: &[ServiceKind]) -> String {
    kinds.iter().map(|k| k.id()).collect::<Vec<_>>().join(", ")
}

fn start(cfg: &Config, out: Out) -> ExitCode {
    match supervisor::start(cfg) {
        Ok((outcome, info)) => {
            let settings = Settings::load(cfg).supervisor;
            let action = match outcome {
                StartOutcome::Started => "started",
                StartOutcome::AlreadyRunning => "already_running",
            };
            report(out, &settings, Some(&info), Some(action));
            if out.human() {
                print_started(outcome, &info);
            }
            ExitCode::SUCCESS
        }
        Err(e) => fail(cfg, out, &e),
    }
}

fn print_started(outcome: StartOutcome, info: &Info) {
    let kept = info.kept();
    let keeps = if kept.is_empty() {
        "nothing runs yet; it keeps what you start".to_owned()
    } else {
        format!("keeping {} running", ids(&kept))
    };
    match outcome {
        StartOutcome::Started => println!(
            "{GREEN}✓{GREEN:#} wsvd started (PID {}): {keeps}.",
            info.pid
        ),
        StartOutcome::AlreadyRunning => {
            println!(
                "{DIM}•{DIM:#} wsvd is already running (PID {}): {keeps}.",
                info.pid
            );
        }
    }
}

fn stop(cfg: &Config, out: Out) -> ExitCode {
    match supervisor::stop(cfg) {
        Ok(pid) => {
            let settings = Settings::load(cfg).supervisor;
            report(
                out,
                &settings,
                None,
                Some(if pid.is_some() {
                    "stopped"
                } else {
                    "not_running"
                }),
            );
            if out.human() {
                match pid {
                    Some(pid) => println!(
                        "{GREEN}✓{GREEN:#} wsvd stopped (PID {pid}). The services keep running."
                    ),
                    None => println!("{DIM}•{DIM:#} wsvd is not running."),
                }
                if settings.auto_start {
                    println!(
                        "  {DIM}It starts again with `wsv stack start` or wsv-gui (turn that off: wsv supervisor disable).{DIM:#}"
                    );
                }
            }
            ExitCode::SUCCESS
        }
        Err(e) => fail(cfg, out, &e),
    }
}

fn restart(cfg: &Config, out: Out) -> ExitCode {
    if let Err(e) = supervisor::stop(cfg) {
        return fail(cfg, out, &e);
    }
    match supervisor::start(cfg) {
        Ok((_, info)) => {
            let settings = Settings::load(cfg).supervisor;
            report(out, &settings, Some(&info), Some("restarted"));
            if out.human() {
                print_started(StartOutcome::Started, &info);
            }
            ExitCode::SUCCESS
        }
        Err(e) => fail(cfg, out, &e),
    }
}

fn save(cfg: &Config, settings: &Settings) -> Result<(), Error> {
    settings.save(cfg)?;
    supervisor::reload(cfg);
    Ok(())
}

/// `enable` / `disable`: the auto-start setting, then start or stop it.
fn set_auto(cfg: &Config, out: Out, on: bool) -> ExitCode {
    let mut settings = Settings::load(cfg);
    settings.supervisor.auto_start = on;
    if let Err(e) = save(cfg, &settings) {
        return fail(cfg, out, &e);
    }
    if out.human() {
        println!(
            "{GREEN}✓{GREEN:#} Auto-start {}: wsvd {} with `wsv stack start` and when wsv-gui opens.",
            on_off(on),
            if on { "starts" } else { "no longer starts" }
        );
    }
    if on { start(cfg, out) } else { stop(cfg, out) }
}

fn parse_on_off(v: Option<&str>) -> Option<bool> {
    v.map(|v| v == "on")
}

fn config(cfg: &Config, out: Out, auto_start: Option<&str>, restart: Option<&str>) -> ExitCode {
    let mut settings = Settings::load(cfg);
    let (auto_start, restart) = (parse_on_off(auto_start), parse_on_off(restart));
    let changed = auto_start.is_some() || restart.is_some();
    if let Some(v) = auto_start {
        settings.supervisor.auto_start = v;
    }
    if let Some(v) = restart {
        settings.supervisor.restart_crashed = v;
    }
    if changed && let Err(e) = save(cfg, &settings) {
        return fail(cfg, out, &e);
    }
    let s = settings.supervisor;
    report(
        out,
        &s,
        supervisor::info(cfg).as_ref(),
        changed.then_some("saved"),
    );
    if out.human() {
        if changed {
            eprintln!(
                "{GREEN}✓{GREEN:#} Saved: {}",
                wsv_core::settings::path(cfg).display()
            );
        }
        println!(
            "auto-start       {}  {DIM}(start wsvd with `wsv stack start` and wsv-gui){DIM:#}",
            on_off(s.auto_start)
        );
        println!(
            "restart-crashed  {}  {DIM}(restart services that stop unexpectedly){DIM:#}",
            on_off(s.restart_crashed)
        );
    }
    ExitCode::SUCCESS
}
