//! Terminal output: colors (off when piped or with NO_COLOR), symbols, JSON.

use crate::prompt;
use anstream::{eprintln, println};
use anstyle::{AnsiColor, Style};
use indicatif::{ProgressBar, ProgressDrawTarget, ProgressStyle};
use serde::Serialize;
use std::sync::Mutex;
use wsv_core::install::UpgradeWarning;
use wsv_core::{Error, Reporter};

pub const GREEN: Style = AnsiColor::Green.on_default();
pub const RED: Style = AnsiColor::Red.on_default();
pub const YELLOW: Style = AnsiColor::Yellow.on_default();
pub const CYAN: Style = AnsiColor::Cyan.on_default();
pub const DIM: Style = Style::new().dimmed();
pub const BOLD: Style = Style::new().bold();

#[derive(Debug, Clone, Copy)]
pub struct Out {
    pub json: bool,
    pub verbose: bool,
    pub quiet: bool,
}

impl Out {
    /// Human-readable output wanted on stdout.
    pub fn human(&self) -> bool {
        !self.json && !self.quiet
    }

    pub fn print_json(&self, value: &impl Serialize) {
        if self.json {
            match serde_json::to_string_pretty(value) {
                Ok(s) => println!("{s}"),
                Err(e) => eprintln!("{RED}error:{RED:#} could not encode JSON: {e}"),
            }
        }
    }

    /// Errors go to stderr, even with `-q`; never in `--json` mode (the
    /// JSON document carries them).
    pub fn error(&self, context: &str, err: &Error) {
        if self.json {
            return;
        }
        let mut lines = err.message.lines();
        let first = lines.next().unwrap_or_default();
        eprintln!("{RED}✗{RED:#} {context}{first}");
        for line in lines {
            eprintln!("  {line}");
        }
        if let Some(hint) = &err.hint {
            let mut hint_lines = hint.lines();
            eprintln!(
                "  {CYAN}fix:{CYAN:#} {}",
                hint_lines.next().unwrap_or_default()
            );
            for line in hint_lines {
                eprintln!("       {line}");
            }
        }
    }
}

/// Prints steps and warnings as they happen (to stderr, so stdout stays
/// clean for results); in JSON mode it collects warnings instead.
pub struct CliReporter {
    out: Out,
    warnings: Mutex<Vec<String>>,
    /// The progress bar of the task in flight (downloads, extraction).
    bar: Mutex<Option<ProgressBar>>,
    /// `--yes`: agree to upgrades that can't be undone.
    yes: bool,
}

impl CliReporter {
    pub fn new(out: Out) -> Self {
        Self {
            out,
            warnings: Mutex::new(Vec::new()),
            bar: Mutex::new(None),
            yes: false,
        }
    }

    pub fn assume_yes(mut self, yes: bool) -> Self {
        self.yes = yes;
        self
    }

    fn bar(&self) -> Option<ProgressBar> {
        self.bar.lock().ok().and_then(|b| b.clone())
    }

    pub fn take_warnings(&self) -> Vec<String> {
        self.warnings
            .lock()
            .map(|mut w| std::mem::take(&mut *w))
            .unwrap_or_default()
    }
}

impl Reporter for CliReporter {
    fn confirm_upgrade(&self, w: &UpgradeWarning) -> Result<(), Error> {
        if !self.yes && !prompt::interactive(self.out) {
            return Err(w.refusal());
        }
        self.warn(&format!("{}\n{}", w.title(), w.points.join("\n")));
        if self.yes {
            return Ok(());
        }
        eprintln!(
            "  Back up first, while MySQL runs:\n  {CYAN}{}{CYAN:#}",
            w.backup_command
        );
        match prompt::confirm(&format!("Switch to MySQL {}?", w.to), false) {
            Ok(true) => Ok(()),
            _ => Err(Error::new("Cancelled: nothing was changed.")),
        }
    }
    fn step(&self, message: &str) {
        if self.out.human() {
            eprintln!("{DIM}› {message}…{DIM:#}");
        }
    }

    fn warn(&self, message: &str) {
        if let Ok(mut w) = self.warnings.lock() {
            w.push(message.to_owned());
        }
        if self.out.human() {
            let mut lines = message.lines();
            eprintln!("{YELLOW}!{YELLOW:#} {}", lines.next().unwrap_or_default());
            for line in lines {
                eprintln!("  {line}");
            }
        }
    }

    fn note(&self, message: &str) {
        if self.out.human() {
            for line in message.lines() {
                eprintln!("  {DIM}{line}{DIM:#}");
            }
        }
    }

    fn progress_start(&self, label: &str, total: Option<u64>) {
        if !self.out.human() {
            return;
        }
        let target = ProgressDrawTarget::stderr_with_hz(10);
        let bar = match total {
            Some(t) => ProgressBar::with_draw_target(Some(t), target).with_style(
                ProgressStyle::with_template(
                    "  {prefix:<11} {bar:28.cyan/dim} {bytes:>10}/{total_bytes:<10} {binary_bytes_per_sec:>12}  {eta}",
                )
                .unwrap_or_else(|_| ProgressStyle::default_bar())
                .progress_chars("━━─"),
            ),
            None => ProgressBar::with_draw_target(None, target).with_style(
                ProgressStyle::with_template("  {spinner} {prefix:<11} {bytes:>10} {binary_bytes_per_sec:>12}")
                    .unwrap_or_else(|_| ProgressStyle::default_spinner()),
            ),
        };
        bar.set_prefix(label.to_owned());
        if let Ok(mut slot) = self.bar.lock() {
            *slot = Some(bar);
        }
    }

    fn progress_advance(&self, amount: u64) {
        if let Some(bar) = self.bar() {
            bar.inc(amount);
        }
    }

    fn progress_end(&self) {
        if let Some(bar) = self.bar.lock().ok().and_then(|mut b| b.take()) {
            bar.finish_and_clear();
        }
    }
}

/// "2h 13m", "45s", "3d 4h"
pub fn format_uptime(secs: u64) -> String {
    let (d, h, m, s) = (secs / 86_400, secs / 3600 % 24, secs / 60 % 60, secs % 60);
    match (d, h, m) {
        (0, 0, 0) => format!("{s}s"),
        (0, 0, _) => format!("{m}m {s}s"),
        (0, _, _) => format!("{h}h {m}m"),
        _ => format!("{d}d {h}h"),
    }
}

/// ":80", ":9000-9003", ":9000,9002"
pub fn format_ports(ports: &[u16]) -> String {
    match ports {
        [] => String::new(),
        [p] => format!(":{p}"),
        [first, .., last] if usize::from(last - first) + 1 == ports.len() => {
            format!(":{first}-{last}")
        }
        _ => format!(
            ":{}",
            ports
                .iter()
                .map(u16::to_string)
                .collect::<Vec<_>>()
                .join(",")
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uptime() {
        assert_eq!(format_uptime(5), "5s");
        assert_eq!(format_uptime(125), "2m 5s");
        assert_eq!(format_uptime(7980), "2h 13m");
        assert_eq!(format_uptime(273_600), "3d 4h");
    }

    #[test]
    fn ports() {
        assert_eq!(format_ports(&[80]), ":80");
        assert_eq!(format_ports(&[9000, 9001, 9002, 9003]), ":9000-9003");
        assert_eq!(format_ports(&[9000, 9002]), ":9000,9002");
    }
}
