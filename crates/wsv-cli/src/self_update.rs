//! `wsv self-update`: what the app's Settings > Updates does, from a
//! terminal: check, show the version and what changed, ask, install.

use crate::cli::SelfUpdateArgs;
use crate::output::{BOLD, CliReporter, DIM, GREEN, Out, YELLOW};
use crate::prompt;
use anstream::println;
use serde::Serialize;
use std::process::ExitCode;
use wsv_core::update::{self, Found, Offer};
use wsv_core::{Config, Error, VERSION, supervisor};

#[derive(Serialize)]
struct Report<'a> {
    ok: bool,
    /// This copy's version.
    current: &'static str,
    /// The newer release (`null`: this is the newest).
    available: Option<Release<'a>>,
    /// It was installed now.
    installed: bool,
    /// What to restart to run the new version.
    notes: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<&'a Error>,
}

#[derive(Serialize)]
struct Release<'a> {
    version: &'a str,
    notes: Option<&'a str>,
}

impl<'a> Report<'a> {
    fn new(offer: Option<&'a Offer>) -> Self {
        Self {
            ok: true,
            current: VERSION,
            available: offer.map(|o| Release {
                version: &o.version,
                notes: o.notes.as_deref(),
            }),
            installed: false,
            notes: Vec::new(),
            error: None,
        }
    }
}

pub fn run(args: &SelfUpdateArgs, cfg: &Config, out: Out) -> ExitCode {
    let fail = |offer: Option<&Offer>, e: &Error| {
        out.print_json(&Report {
            ok: false,
            error: Some(e),
            ..Report::new(offer)
        });
        out.error("", e);
        ExitCode::FAILURE
    };
    // What an earlier update left, now that nothing runs from it.
    update::clean_up();
    let offer = match update::check() {
        Ok(Found::Newer(offer)) => offer,
        Ok(Found::UpToDate) => {
            out.print_json(&Report::new(None));
            if out.human() {
                println!("{GREEN}✓{GREEN:#} wsv {VERSION} is the newest release.");
            }
            return ExitCode::SUCCESS;
        }
        Err(e) => return fail(None, &e),
    };
    if out.human() {
        println!(
            "{BOLD}wsv {}{BOLD:#} is available {DIM}(this is {VERSION}){DIM:#}",
            offer.version
        );
        for line in offer.notes.iter().flat_map(|n| n.lines()) {
            println!("  {DIM}{line}{DIM:#}");
        }
    }
    if args.check {
        out.print_json(&Report::new(Some(&offer)));
        if out.human() {
            println!("Install it with: wsv self-update");
        }
        return ExitCode::SUCCESS;
    }
    // Before the question: a copy that can't update itself says why.
    if let Err(e) = update::installation() {
        return fail(Some(&offer), &e);
    }
    if !args.yes {
        if !prompt::interactive(out) {
            let e = prompt::not_interactive(
                "Installing an update needs your confirmation",
                "Confirm with: wsv self-update --yes. Only look with: wsv self-update --check",
            );
            return fail(Some(&offer), &e);
        }
        if !prompt::confirm(&format!("Install wsv {}?", offer.version), true).unwrap_or(false) {
            println!("Nothing was changed.");
            return ExitCode::SUCCESS;
        }
    }
    // Asked before: afterwards their program files have other names.
    let app = update::app_running();
    let wsvd = supervisor::info(cfg).is_some();
    if let Err(e) = update::install(cfg, &offer, &CliReporter::new(out)) {
        return fail(Some(&offer), &e);
    }
    #[cfg(windows)]
    update::delete_own_copy_after_exit();
    let mut notes = Vec::new();
    if app {
        notes.push(
            "The desktop app is open and still runs the old version: quit it from its tray icon and open it again."
                .to_owned(),
        );
    }
    // The app restarts an outdated wsvd itself when it opens.
    if wsvd {
        notes.push(
            "The supervisor still runs the old version: wsv supervisor restart (the services keep running)."
                .to_owned(),
        );
    }
    if out.human() {
        println!("{GREEN}✓{GREEN:#} wsv {} is installed.", offer.version);
        for n in &notes {
            println!("  {YELLOW}!{YELLOW:#} {n}");
        }
    }
    out.print_json(&Report {
        installed: true,
        notes,
        ..Report::new(Some(&offer))
    });
    ExitCode::SUCCESS
}
