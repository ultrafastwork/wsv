//! `wsv stack status|start|stop|restart`

use crate::cli::StackCommand;
use crate::output::{
    BOLD, CYAN, CliReporter, DIM, GREEN, Out, RED, YELLOW, format_ports, format_uptime,
};
use anstream::println;
use serde::Serialize;
use std::process::ExitCode;
use std::time::Instant;
use wsv_core::catalog::Catalog;
use wsv_core::fsutil::posix;
use wsv_core::install::{self as installer, InstallAction, InstallOptions, InstallReport};
use wsv_core::service::{self, OutcomeKind, PoolStatus, ServiceStatus, State};
use wsv_core::supervisor::{self, Control};
use wsv_core::upstream::{self, Freshness};
use wsv_core::versions::{self, ActiveState, StackVersions, UseAction, UseReport};
use wsv_core::{Config, Error, Reporter, ServiceKind};

/// `status` exit code when a requested service isn't fully running.
const EXIT_NOT_RUNNING: u8 = 3;

pub fn run(cmd: StackCommand, cfg: &Config, out: Out) -> ExitCode {
    // "All" for status/start/stop: the core services plus installed
    // optional ones (Redis, Valkey, Mailpit), so they never fail for not
    // being there.
    let running_set = |one: Option<ServiceKind>, order: &[ServiceKind]| {
        one.map_or_else(|| service::default_set(cfg, order), |k| vec![k])
    };
    match cmd {
        StackCommand::Status { service } => {
            status(cfg, out, &running_set(service, &ServiceKind::ALL))
        }
        StackCommand::Start { service } => act(
            cfg,
            out,
            Action::Start,
            // Redis and Valkey share a port: only one of them.
            &service::startable(&running_set(service, &ServiceKind::START_ORDER)),
        ),
        StackCommand::Stop { service } => act(
            cfg,
            out,
            Action::Stop,
            &running_set(service, &ServiceKind::STOP_ORDER),
        ),
        StackCommand::Restart { service } => act(cfg, out, Action::Restart, &[service]),
        // Optional stacks are installed only when named.
        StackCommand::Install {
            stack,
            version,
            force,
            system,
            no_activate,
            yes,
        } => install(
            cfg,
            out,
            &kinds(stack, &core(&ServiceKind::ALL)),
            &InstallOptions {
                version,
                force,
                system,
                no_activate,
            },
            yes,
        ),
        // Every stack, so the optional ones can be discovered.
        StackCommand::List { stack } => list(cfg, out, &kinds(stack, &ServiceKind::ALL)),
        StackCommand::Use {
            stack,
            version,
            yes,
        } => use_version(cfg, out, stack, version.as_deref(), yes),
        // The core stacks plus installed optional ones.
        StackCommand::Outdated { stack } => {
            outdated(cfg, out, &running_set(stack, &ServiceKind::ALL))
        }
    }
}

fn core(order: &[ServiceKind]) -> Vec<ServiceKind> {
    order.iter().copied().filter(|k| k.is_core()).collect()
}

fn load_catalog(out: Out) -> Option<Catalog> {
    match Catalog::embedded() {
        Ok(c) => Some(c),
        Err(e) => {
            out.print_json(&Failure {
                ok: false,
                error: &e,
            });
            out.error("", &e);
            None
        }
    }
}

#[derive(Serialize)]
struct Failure<'a> {
    ok: bool,
    error: &'a Error,
}

fn kinds(one: Option<ServiceKind>, all: &[ServiceKind]) -> Vec<ServiceKind> {
    one.map_or_else(|| all.to_vec(), |k| vec![k])
}

// ---------------------------------------------------------------------------
// status

#[derive(Serialize)]
struct StatusReport<'a> {
    ok: bool,
    services: &'a [ServiceStatus],
    /// The supervisor, when one runs.
    #[serde(skip_serializing_if = "Option::is_none")]
    supervisor: Option<SupervisorBrief>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<&'a Error>,
}

#[derive(Serialize)]
struct SupervisorBrief {
    pid: u32,
    version: String,
    /// The services it keeps running.
    keeps: Vec<ServiceKind>,
    /// The ones it stopped restarting (they kept stopping).
    gave_up: Vec<ServiceKind>,
}

impl From<&supervisor::Info> for SupervisorBrief {
    fn from(i: &supervisor::Info) -> Self {
        Self {
            pid: i.pid,
            version: i.version.clone(),
            keeps: i.kept(),
            gave_up: i
                .services
                .iter()
                .filter(|w| w.gave_up)
                .map(|w| w.service)
                .collect(),
        }
    }
}

fn status(cfg: &Config, out: Out, kinds: &[ServiceKind]) -> ExitCode {
    // In parallel: the supervisor answers while the services are checked.
    let (statuses, sup) = std::thread::scope(|s| {
        let sup = s.spawn(|| supervisor::info(cfg));
        let statuses = service::status_of(cfg, kinds);
        (statuses, sup.join().ok().flatten())
    });
    let statuses = match statuses {
        Ok(s) => s,
        Err(e) => {
            out.print_json(&StatusReport {
                ok: false,
                services: &[],
                supervisor: None,
                error: Some(&e),
            });
            out.error("", &e);
            return ExitCode::FAILURE;
        }
    };
    let ok = statuses.iter().all(|s| s.state == State::Running);
    out.print_json(&StatusReport {
        ok,
        services: &statuses,
        supervisor: sup.as_ref().map(SupervisorBrief::from),
        error: None,
    });
    if out.human() {
        print_status_table(&statuses, out.verbose);
        if let Some(info) = &sup {
            print_supervisor_line(info);
        }
    }
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(EXIT_NOT_RUNNING)
    }
}

/// Under the table: what wsvd keeps, and what it gave up on.
fn print_supervisor_line(info: &supervisor::Info) {
    let kept = info.kept();
    let keeps = if kept.is_empty() {
        "nothing".to_owned()
    } else {
        kept.iter().map(|k| k.id()).collect::<Vec<_>>().join(", ")
    };
    println!("{DIM}wsvd keeps {keeps} running (PID {}){DIM:#}", info.pid);
    for w in info.services.iter().filter(|w| w.gave_up) {
        println!(
            "{YELLOW}!{YELLOW:#} wsvd gave up restarting {} (it kept stopping). Retry: wsv stack start {}",
            w.service.display_name(),
            w.service.id()
        );
    }
}

fn print_status_table(statuses: &[ServiceStatus], verbose: bool) {
    let version = |s: &ServiceStatus| s.version.clone().unwrap_or_else(|| "?".into());
    let ports =
        |s: &ServiceStatus| format_ports(&s.ports.iter().map(|p| p.port).collect::<Vec<_>>());
    let w_id = statuses
        .iter()
        .map(|s| s.service.id().len())
        .max()
        .unwrap_or(0)
        .max(5);
    let w_ver = statuses.iter().map(|s| version(s).len()).max().unwrap_or(0);
    let w_port = statuses.iter().map(|s| ports(s).len()).max().unwrap_or(0);

    for s in statuses {
        let (sym, style, word) = match s.state {
            State::Running => ("●", GREEN, "running"),
            State::Degraded => ("◐", YELLOW, "degraded"),
            State::Stopped => ("○", RED, "stopped"),
        };
        let mut line = format!(
            "{style}{sym}{style:#} {BOLD}{:<w_id$}{BOLD:#}  {:<w_ver$}  {style}{word:<8}{style:#}  {DIM}{:<w_port$}{DIM:#}",
            s.service.id(),
            version(s),
            ports(s),
        );
        if !s.pids.is_empty() {
            line.push_str(&format!("  {DIM}{}{DIM:#}", format_pids(&s.pids)));
        }
        if let Some(up) = s.uptime_secs.filter(|_| s.state != State::Stopped) {
            line.push_str(&format!("  {DIM}up {}{DIM:#}", format_uptime(up)));
        }
        if let Some(url) = s.url.as_deref().filter(|_| s.state != State::Stopped) {
            line.push_str(&format!("  {CYAN}{url}{CYAN:#}"));
        }
        if !s.installed {
            line.push_str(&format!(
                "  {YELLOW}not installed{YELLOW:#} {DIM}(wsv stack install {}){DIM:#}",
                s.service.id()
            ));
        }
        println!("{}", line.trim_end());

        for issue in &s.issues {
            println!("    {YELLOW}!{YELLOW:#} {issue}");
        }
        if s.state == State::Stopped || verbose {
            for f in service::describe_installs(&s.foreign) {
                println!("    {DIM}other install running (not managed by wsv): {f}{DIM:#}");
            }
        }
        if verbose {
            print_details(s);
        }
        for pool in &s.pools {
            print_pool(pool, w_id, verbose);
        }
    }
}

/// A pinned PHP version's pool, under PHP's line:
/// `  └ 8.3.37  running  :18300-18303  pids 1 +3  up 2m  blog, shop`
fn print_pool(p: &PoolStatus, w_id: usize, verbose: bool) {
    let (sym, style, word) = match p.state {
        State::Running => ("●", GREEN, "running"),
        State::Degraded => ("◐", YELLOW, "degraded"),
        State::Stopped => ("○", RED, "stopped"),
    };
    let version = p.version.clone().unwrap_or_else(|| p.php.to_string());
    let ports = format_ports(&p.ports.iter().map(|x| x.port).collect::<Vec<_>>());
    let pad = w_id.saturating_sub(2);
    let mut line = format!(
        "  {DIM}└{DIM:#} {style}{sym}{style:#} {:<pad$}  {style}{word:<8}{style:#}  {DIM}{ports}{DIM:#}",
        version
    );
    if !p.pids.is_empty() {
        line.push_str(&format!("  {DIM}{}{DIM:#}", format_pids(&p.pids)));
    }
    if let Some(up) = p.uptime_secs.filter(|_| p.state != State::Stopped) {
        line.push_str(&format!("  {DIM}up {}{DIM:#}", format_uptime(up)));
    }
    if p.sites.is_empty() {
        line.push_str(&format!("  {DIM}(no site){DIM:#}"));
    } else {
        line.push_str(&format!("  {CYAN}{}{CYAN:#}", p.sites.join(", ")));
    }
    println!("{}", line.trim_end());
    // Issues of a missing version are on PHP's own line already.
    for issue in p.issues.iter().filter(|_| p.version.is_some()) {
        println!("      {YELLOW}!{YELLOW:#} {issue}");
    }
    if verbose {
        let row = |k: &str, v: String| println!("      {DIM}{k:<10}{DIM:#} {v}");
        if let Some(path) = &p.install_path {
            row("path", path.display().to_string());
        }
        if let Some(w) = &p.watchdog_pids {
            row(
                "watchdog",
                if w.is_empty() {
                    "not running".into()
                } else {
                    join(w)
                },
            );
        }
    }
}

fn print_details(s: &ServiceStatus) {
    let row = |k: &str, v: String| println!("    {DIM}{k:<10}{DIM:#} {v}");
    row("path", s.install_path.display().to_string());
    if let Some(v) = &s.server_version {
        row("server", format!("MySQL {v}"));
    }
    if !s.pids.is_empty() {
        row("pids", join(&s.pids));
    }
    if let Some(w) = &s.watchdog_pids {
        row(
            "watchdog",
            if w.is_empty() {
                "not running".into()
            } else {
                join(w)
            },
        );
    }
    if let Some(svc) = &s.os_service {
        row("service", format!("Windows service \"{svc}\""));
    }
    if let Some(url) = &s.url {
        row("web", url.clone());
    }
    for p in &s.ports {
        let state = if p.listening {
            format!("listening (PID {})", join(&p.pids))
        } else {
            "closed".into()
        };
        row(&format!("port {}", p.port), state);
    }
}

fn join(pids: &[u32]) -> String {
    pids.iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

fn format_pids(pids: &[u32]) -> String {
    match pids {
        [one] => format!("pid {one}"),
        [a, b] => format!("pids {a}, {b}"),
        [first, rest @ ..] => format!("pids {first} +{}", rest.len()),
        [] => String::new(),
    }
}

// ---------------------------------------------------------------------------
// start / stop / restart

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Action {
    Start,
    Stop,
    Restart,
}

#[derive(Serialize)]
struct ActionResult {
    service: ServiceKind,
    action: Action,
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    outcome: Option<OutcomeKind>,
    message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<Error>,
    warnings: Vec<String>,
    elapsed_ms: u128,
}

#[derive(Serialize)]
struct ActionReport {
    ok: bool,
    results: Vec<ActionResult>,
    /// The supervisor this command started (auto-start), or why it couldn't.
    #[serde(skip_serializing_if = "Option::is_none")]
    supervisor: Option<AutoStart>,
}

#[derive(Serialize)]
struct AutoStart {
    started: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pid: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<Error>,
}

fn act(cfg: &Config, out: Out, action: Action, kinds: &[ServiceKind]) -> ExitCode {
    let reporter = CliReporter::new(out);
    let mut results = Vec::new();
    let control = match action {
        Action::Start => Control::Start,
        Action::Stop => Control::Stop,
        Action::Restart => Control::Restart,
    };
    // One after another, in dependency order; a failure doesn't stop the rest.
    for &kind in kinds {
        let t0 = Instant::now();
        // As a client of the supervisor, if one runs (hold, then want).
        let result = supervisor::control(cfg, kind, control, &reporter);
        let elapsed = t0.elapsed();
        let warnings = reporter.take_warnings();
        let res = match result {
            Ok(o) => {
                if out.human() {
                    print_outcome(o.outcome, &o.message, elapsed.as_secs_f64());
                }
                ActionResult {
                    service: kind,
                    action,
                    ok: true,
                    outcome: Some(o.outcome),
                    message: o.message,
                    error: None,
                    warnings,
                    elapsed_ms: elapsed.as_millis(),
                }
            }
            Err(e) => {
                out.error(&format!("{}: ", kind.display_name()), &e);
                ActionResult {
                    service: kind,
                    action,
                    ok: false,
                    outcome: None,
                    message: e.message.clone(),
                    error: Some(e),
                    warnings,
                    elapsed_ms: elapsed.as_millis(),
                }
            }
        };
        results.push(res);
    }
    // After the services: a new supervisor keeps what runs then.
    let auto = (action != Action::Stop)
        .then(|| supervisor::auto_start(cfg))
        .flatten()
        .map(|r| match r {
            Ok(info) => {
                if out.human() {
                    println!(
                        "{DIM}•{DIM:#} wsvd started (PID {}): it keeps the services running.",
                        info.pid
                    );
                }
                AutoStart {
                    started: true,
                    pid: Some(info.pid),
                    error: None,
                }
            }
            Err(e) => {
                reporter.warn(&format!(
                    "Could not start the supervisor (wsvd): {}{}",
                    e.message,
                    e.hint
                        .as_deref()
                        .map(|h| format!("\n{h}"))
                        .unwrap_or_default()
                ));
                AutoStart {
                    started: false,
                    pid: None,
                    error: Some(e),
                }
            }
        });
    let ok = results.iter().all(|r| r.ok);
    out.print_json(&ActionReport {
        ok,
        results,
        supervisor: auto,
    });
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn print_outcome(kind: OutcomeKind, message: &str, secs: f64) {
    let (sym, style) = match kind {
        OutcomeKind::Started | OutcomeKind::Stopped | OutcomeKind::Restarted => ("✓", GREEN),
        OutcomeKind::AlreadyRunning | OutcomeKind::NotRunning => ("•", DIM),
    };
    let mut lines = message.lines();
    let first = lines.next().unwrap_or_default();
    let timing = if secs >= 0.1 {
        format!(" {DIM}({secs:.1}s){DIM:#}")
    } else {
        String::new()
    };
    println!("{style}{sym}{style:#} {first}{timing}");
    for line in lines {
        println!("  {DIM}{line}{DIM:#}");
    }
}

// ---------------------------------------------------------------------------
// install / use

/// One stack's result: the report, or what failed.
#[derive(Serialize)]
struct StackResult<T: Serialize> {
    ok: bool,
    #[serde(flatten)]
    detail: Detail<T>,
    warnings: Vec<String>,
    elapsed_ms: u128,
}

#[derive(Serialize)]
#[serde(untagged)]
enum Detail<T: Serialize> {
    Done(T),
    Failed { stack: ServiceKind, error: Error },
}

#[derive(Serialize)]
struct StackResults<T: Serialize> {
    ok: bool,
    results: Vec<StackResult<T>>,
}

/// Run `f` for each stack, printing as it goes; a failure doesn't stop the rest.
fn per_stack<T: Serialize>(
    out: Out,
    yes: bool,
    kinds: &[ServiceKind],
    f: impl Fn(ServiceKind, &CliReporter) -> Result<T, Error>,
    print: impl Fn(&T, f64),
) -> ExitCode {
    let reporter = CliReporter::new(out).assume_yes(yes);
    let mut results = Vec::new();
    for &kind in kinds {
        let t0 = Instant::now();
        let result = f(kind, &reporter);
        let elapsed = t0.elapsed();
        let detail = match result {
            Ok(report) => {
                if out.human() {
                    print(&report, elapsed.as_secs_f64());
                }
                Detail::Done(report)
            }
            Err(error) => {
                out.error(&format!("{}: ", kind.stack_name()), &error);
                Detail::Failed { stack: kind, error }
            }
        };
        results.push(StackResult {
            ok: matches!(detail, Detail::Done(_)),
            detail,
            warnings: reporter.take_warnings(),
            elapsed_ms: elapsed.as_millis(),
        });
    }
    let ok = results.iter().all(|r| r.ok);
    out.print_json(&StackResults { ok, results });
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn install(
    cfg: &Config,
    out: Out,
    kinds: &[ServiceKind],
    opts: &InstallOptions,
    yes: bool,
) -> ExitCode {
    let Some(catalog) = load_catalog(out) else {
        return ExitCode::FAILURE;
    };
    per_stack(
        out,
        yes,
        kinds,
        |kind, r| installer::install(cfg, &catalog, kind, opts, r),
        |rep: &InstallReport, secs| {
            let changed = !matches!(
                rep.action,
                InstallAction::AlreadyInstalled
                    | InstallAction::UpgradeAvailable
                    | InstallAction::AlreadyDownloaded
            );
            print_result(changed, &rep.message, &rep.notes, secs);
        },
    )
}

fn use_version(
    cfg: &Config,
    out: Out,
    kind: ServiceKind,
    spec: Option<&str>,
    yes: bool,
) -> ExitCode {
    let Some(catalog) = load_catalog(out) else {
        return ExitCode::FAILURE;
    };
    per_stack(
        out,
        yes,
        &[kind],
        |kind, r| versions::use_version(cfg, &catalog, kind, spec, r),
        |rep: &UseReport, secs| {
            print_result(
                rep.action == UseAction::Switched,
                &rep.message,
                &rep.notes,
                secs,
            );
        },
    )
}

fn print_result(changed: bool, message: &str, notes: &[String], secs: f64) {
    let (sym, style) = if changed {
        ("✓", GREEN)
    } else {
        ("•", DIM)
    };
    let timing = if changed && secs >= 0.1 {
        format!(" {DIM}({secs:.1}s){DIM:#}")
    } else {
        String::new()
    };
    println!("{style}{sym}{style:#} {message}{timing}");
    for note in notes {
        println!("  {DIM}{note}{DIM:#}");
    }
}

// ---------------------------------------------------------------------------
// list

#[derive(Serialize)]
struct ListReport {
    ok: bool,
    stacks: Vec<StackVersions>,
}

fn list(cfg: &Config, out: Out, kinds: &[ServiceKind]) -> ExitCode {
    let Some(catalog) = load_catalog(out) else {
        return ExitCode::FAILURE;
    };
    let stacks: Vec<StackVersions> = kinds
        .iter()
        .map(|&k| versions::list(cfg, &catalog, k))
        .collect();
    out.print_json(&ListReport {
        ok: true,
        stacks: stacks.clone(),
    });
    if out.human() {
        for (i, s) in stacks.iter().enumerate() {
            if i > 0 {
                println!();
            }
            print_versions(s);
        }
    }
    ExitCode::SUCCESS
}

fn print_versions(s: &StackVersions) {
    println!(
        "{BOLD}{}{BOLD:#}  {DIM}{}{DIM:#}",
        s.name,
        posix(&s.base_path)
    );
    let width = s
        .versions
        .iter()
        .map(|v| v.version.len())
        .max()
        .unwrap_or(0);
    for v in &s.versions {
        let marker = if v.active {
            format!("{GREEN}*{GREEN:#}")
        } else {
            " ".into()
        };
        let version = if v.active {
            format!("{BOLD}{:<width$}{BOLD:#}", v.version)
        } else {
            format!("{:<width$}", v.version)
        };
        let mut tags = vec![if v.installed {
            format!("{GREEN}installed{GREEN:#}")
        } else {
            format!("{DIM}available{DIM:#}")
        }];
        if v.default {
            tags.push(format!("{CYAN}default{CYAN:#}"));
        }
        if v.system_copy {
            tags.push(format!("{DIM}from the system{DIM:#}"));
        } else if !v.in_catalog {
            tags.push(format!("{YELLOW}not in catalog{YELLOW:#}"));
        }
        println!("  {marker} {version}  {}", tags.join(", "));
    }
    let id = s.stack.id();
    if s.system {
        let how = if s.default.is_some() {
            "or use the system's"
        } else {
            "no download for this OS; uses the system's"
        };
        println!("  {DIM}({how}: wsv stack install {id} --system){DIM:#}");
    }
    match s.active_state {
        ActiveState::None => println!("  {DIM}(no active install: wsv stack install {id}){DIM:#}"),
        ActiveState::Unknown => {
            println!("  {YELLOW}*{YELLOW:#} active version unknown (no .wsv-version marker)")
        }
        ActiveState::Unlisted => println!(
            "  {GREEN}*{GREEN:#} {BOLD}{}{BOLD:#}  active (no {id}-{} folder)",
            s.active.as_deref().unwrap_or_default(),
            s.active.as_deref().unwrap_or_default()
        ),
        ActiveState::Listed => {}
    }
}

// ---------------------------------------------------------------------------
// outdated

#[derive(Serialize)]
struct OutdatedReport {
    ok: bool,
    /// Every stack checked is on its newest release, as far as known.
    up_to_date: bool,
    stacks: Vec<Freshness>,
}

fn outdated(cfg: &Config, out: Out, kinds: &[ServiceKind]) -> ExitCode {
    let Some(catalog) = load_catalog(out) else {
        return ExitCode::FAILURE;
    };
    let stacks = upstream::check(cfg, &catalog, kinds);
    let ok = stacks.iter().all(|s| s.error.is_none());
    out.print_json(&OutdatedReport {
        ok,
        up_to_date: stacks.iter().all(Freshness::up_to_date),
        stacks: stacks.clone(),
    });
    if out.human() {
        print_outdated(&stacks, out.verbose);
    }
    for s in stacks.iter().filter(|s| s.error.is_some()) {
        if let Some(e) = &s.error {
            out.error(&format!("{}: ", s.stack.stack_name()), e);
        }
    }
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn print_outdated(stacks: &[Freshness], verbose: bool) {
    let width = stacks.iter().map(|s| s.name.len()).max().unwrap_or(0);
    let mut wsv_behind = false;
    for s in stacks {
        let active = s.active.as_deref().unwrap_or("-");
        let mut notes = Vec::new();
        if let Some(v) = &s.install {
            notes.push(format!(
                "{YELLOW}{v} available{YELLOW:#}: wsv stack install {} --version {v}",
                s.stack.id()
            ));
        }
        if !s.upstream.is_empty() {
            wsv_behind = true;
            notes.push(format!(
                "{CYAN}upstream {}{CYAN:#} {DIM}(not in this wsv's catalog yet){DIM:#}",
                s.upstream.join(", ")
            ));
        }
        if s.error.is_some() {
            notes.push(format!("{RED}upstream not checked{RED:#}"));
        }
        if notes.is_empty() {
            notes.push(format!("{GREEN}up to date{GREEN:#}"));
        }
        println!(
            "{BOLD}{:<width$}{BOLD:#}  {active:<10} {}",
            s.name,
            notes.join("; ")
        );
        if verbose {
            println!(
                "  {DIM}catalog newest {}; source {}{DIM:#}",
                s.catalog.as_deref().unwrap_or("-"),
                s.source.as_deref().unwrap_or("none")
            );
        }
    }
    if wsv_behind {
        println!(
            "{DIM}Newer upstream releases become installable once wsv's catalog lists them (with their checksums): update wsv.{DIM:#}"
        );
    }
}
