//! `wsv uninstall`: show what goes and what stays, ask, remove wsv.

use crate::cli::UninstallArgs;
use crate::output::Out;
use std::process::ExitCode;
use wsv_core::Config;

/// Only the Windows release has an installer.
#[cfg(not(windows))]
pub fn run(_args: &UninstallArgs, _cfg: &Config, out: Out) -> ExitCode {
    #[derive(serde::Serialize)]
    struct Report<'a> {
        ok: bool,
        error: &'a wsv_core::Error,
    }
    let e =
        wsv_core::Error::new("wsv has no installer on this system, so it can't uninstall itself.")
            .hint("Stop it (wsv supervisor stop), then delete the wsv program.");
    out.print_json(&Report {
        ok: false,
        error: &e,
    });
    out.error("", &e);
    ExitCode::FAILURE
}

#[cfg(windows)]
pub use windows::run;

#[cfg(windows)]
mod windows {
    use super::{Config, ExitCode, Out, UninstallArgs};
    use crate::output::{BOLD, CliReporter, DIM, GREEN, RED, YELLOW};
    use crate::prompt;
    use anstream::{eprintln, println};
    use serde::Serialize;
    use wsv_core::Error;
    use wsv_core::fsutil::posix;
    use wsv_core::uninstall::{self, Extras, Plan, Report};

    #[derive(Serialize)]
    struct Json<'a> {
        ok: bool,
        /// "uninstalled", "incomplete", "cancelled", "dry_run"; none with an error.
        #[serde(skip_serializing_if = "Option::is_none")]
        result: Option<&'static str>,
        #[serde(skip_serializing_if = "Option::is_none")]
        plan: Option<&'a Plan>,
        /// The leftovers to remove too.
        extras: Extras,
        #[serde(skip_serializing_if = "Option::is_none")]
        report: Option<&'a Report>,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<&'a Error>,
    }

    pub fn run(args: &UninstallArgs, cfg: &Config, out: Out) -> ExitCode {
        let code = uninstall(args, cfg, out);
        // Started from Windows' Settings: the window would close at once.
        if prompt::interactive(out) && wsv_core::platform::own_console() {
            eprintln!("\n{DIM}Press Enter to close this window.{DIM:#}");
            let _ = std::io::stdin().read_line(&mut String::new());
        }
        code
    }

    fn uninstall(args: &UninstallArgs, cfg: &Config, out: Out) -> ExitCode {
        let mut extras = Extras {
            data: args.remove_data,
            mysql_password: args.remove_mysql_password,
            ca: args.remove_ca,
            hosts: args.remove_hosts,
        };
        let fail = |plan: Option<&Plan>, e: &Error| {
            out.print_json(&Json {
                ok: false,
                result: None,
                plan,
                extras,
                report: None,
                error: Some(e),
            });
            out.error("", e);
            ExitCode::FAILURE
        };
        let plan = match uninstall::plan(cfg) {
            Ok(p) => p,
            Err(e) => return fail(None, &e),
        };
        if out.human() {
            show(&plan);
        }
        if args.dry_run {
            if out.human() {
                show_extras(&plan, extras);
                println!("\n{DIM}Nothing was changed.{DIM:#}");
            }
            out.print_json(&Json {
                ok: true,
                result: Some("dry_run"),
                plan: Some(&plan),
                extras,
                report: None,
                error: None,
            });
            return ExitCode::SUCCESS;
        }
        if !args.yes {
            if !prompt::interactive(out) {
                let e = prompt::not_interactive(
                    "Uninstalling wsv must be confirmed",
                    "See what goes with: wsv uninstall --dry-run. Then confirm with: wsv uninstall --yes",
                );
                return fail(Some(&plan), &e);
            }
            match ask(&plan, extras) {
                Some(chosen) => extras = chosen,
                None => {
                    println!("{DIM}Nothing was changed.{DIM:#}");
                    return ExitCode::SUCCESS;
                }
            }
        } else if out.human() {
            show_extras(&plan, extras);
        }
        let r = CliReporter::new(out);
        let report = match uninstall::run(cfg, extras, &r) {
            Ok(report) => report,
            Err(e) => {
                out.print_json(&Json {
                    ok: false,
                    result: None,
                    plan: Some(&plan),
                    extras,
                    report: None,
                    error: Some(&e),
                });
                out.error("", &e);
                return ExitCode::FAILURE;
            }
        };
        let ok = report.ok();
        out.print_json(&Json {
            ok,
            result: Some(if ok { "uninstalled" } else { "incomplete" }),
            plan: Some(&plan),
            extras,
            report: Some(&report),
            error: None,
        });
        for s in &report.steps {
            if s.ok && out.human() {
                println!("{GREEN}✓{GREEN:#} {}", s.message);
            } else if !s.ok && !out.json {
                eprintln!("{RED}✗{RED:#} {}", s.message);
            }
        }
        if ok && out.human() {
            println!("{GREEN}✓{GREEN:#} {BOLD}wsv is uninstalled.{BOLD:#}");
            println!(
                "  {DIM}Install it again any time (README: Installation): it finds your sites and stacks again{}.{DIM:#}",
                if extras.data {
                    ", except the list of sites"
                } else {
                    ""
                }
            );
        }
        if ok {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        }
    }

    fn show(plan: &Plan) {
        println!("{BOLD}This removes:{BOLD:#}");
        println!("  {}", posix(&plan.folder));
        if plan.path_entry {
            println!("  Its entry in your PATH");
        }
        if let Some(lnk) = &plan.shortcut {
            println!("  Its Start Menu shortcut {DIM}({}){DIM:#}", posix(lnk));
        }
        if plan.installed_app {
            println!("  Its entry in Windows' installed apps");
        }
        let mut stops = Vec::new();
        if plan.app_running {
            stops.push("the wsv app");
        }
        if plan.supervisor_running {
            stops.push("the supervisor (wsvd)");
        }
        if plan.php_running {
            stops.push("PHP, which runs under wsv's watchdog");
        }
        if !stops.is_empty() {
            println!("\n{BOLD}First it stops:{BOLD:#} {}", stops.join(", "));
        }
        if !plan.left_running.is_empty() {
            let names: Vec<&str> = plan.left_running.iter().map(|k| k.display_name()).collect();
            println!(
                "\n{YELLOW}!{YELLOW:#} {} will keep running. To stop everything first: wsv stack stop",
                names.join(", ")
            );
        }
        println!("\n{BOLD}This stays:{BOLD:#}");
        for k in &plan.kept {
            println!("  {k}");
        }
    }

    /// A leftover, for people, and what choosing it sets.
    type Leftover = (String, fn(&mut Extras));

    /// Each leftover there is, what it means, and its switch in [`Extras`].
    fn leftovers(plan: &Plan) -> Vec<Leftover> {
        let l = &plan.leftovers;
        let mut out: Vec<Leftover> = Vec::new();
        if let Some(d) = &l.data {
            out.push((
                format!(
                    "wsv's data folder: settings, logs, the list of your sites ({})",
                    posix(d)
                ),
                |e| e.data = true,
            ));
        }
        if l.mysql_password {
            out.push((
                "The stored MySQL root password (MySQL keeps it: note it down)".into(),
                |e| e.mysql_password = true,
            ));
        }
        if let Some(name) = &l.ca {
            out.push((
                format!("The certificate authority of HTTPS sites ({name}); browsers then warn about them"),
                |e| e.ca = true,
            ));
        }
        if !l.hosts.is_empty() {
            out.push((
                format!("The hosts entries of your sites ({})", l.hosts.join(", ")),
                |e| e.hosts = true,
            ));
        }
        out
    }

    /// The leftovers and whether each goes too.
    fn show_extras(plan: &Plan, extras: Extras) {
        let found = leftovers(plan);
        if !found.is_empty() {
            println!("\n{BOLD}wsv's own leftovers:{BOLD:#}");
        }
        for (text, set) in found {
            let mut with = extras;
            set(&mut with);
            let fate = if with == extras {
                "removed too"
            } else {
                "stays"
            };
            println!("  {text}: {BOLD}{fate}{BOLD:#}");
        }
    }

    /// Which leftovers go too, and the go-ahead. `None`: don't.
    fn ask(plan: &Plan, mut extras: Extras) -> Option<Extras> {
        println!();
        // What a flag chose already isn't asked again.
        let open: Vec<_> = leftovers(plan)
            .into_iter()
            .filter(|(_, set)| {
                let mut with = extras;
                set(&mut with);
                with != extras
            })
            .collect();
        if !open.is_empty() {
            let texts = open.iter().map(|(t, _)| t.clone()).collect();
            for i in
                prompt::select_many("Remove any of these too? (they stay otherwise)", texts).ok()?
            {
                (open[i].1)(&mut extras);
            }
        }
        prompt::confirm("Uninstall wsv?", false)
            .unwrap_or(false)
            .then_some(extras)
    }
}
