//! Prompts (inquire). Only in an interactive terminal: with `--json`, `-q`,
//! or when stdin/stderr isn't a terminal, wsv never asks; commands fail with
//! a message naming the flag to use instead.

use crate::output::Out;
use inquire::error::InquireError;
use inquire::validator::Validation;
use inquire::{Confirm, Password, PasswordDisplayMode, Select, Text};
use std::io::IsTerminal;
use wsv_core::Error;

/// The user pressed Esc or Ctrl+C.
#[derive(Debug)]
pub struct Cancelled;

pub type Answer<T> = Result<T, Cancelled>;

pub fn interactive(out: Out) -> bool {
    !out.json && !out.quiet && std::io::stdin().is_terminal() && std::io::stderr().is_terminal()
}

/// The error for "a question would be needed, but we may not ask".
pub fn not_interactive(what: &str, fix: &str) -> Error {
    Error::new(format!("{what}, but this is not an interactive terminal.")).hint(fix.to_owned())
}

fn answer<T>(r: Result<T, InquireError>) -> Answer<T> {
    r.map_err(|_| Cancelled)
}

pub fn confirm(message: &str, default: bool) -> Answer<bool> {
    answer(Confirm::new(message).with_default(default).prompt())
}

pub fn text(
    message: &str,
    default: Option<&str>,
    validate: fn(&str) -> Result<(), String>,
) -> Answer<String> {
    let mut p = Text::new(message).with_validator(move |s: &str| {
        Ok(match validate(s) {
            Ok(()) => Validation::Valid,
            Err(msg) => Validation::Invalid(msg.into()),
        })
    });
    if let Some(d) = default {
        p = p.with_default(d);
    }
    answer(p.prompt())
}

/// A password, typed once (`confirm`: typed twice).
pub fn password(message: &str, confirm: bool, allow_empty: bool) -> Answer<String> {
    let mut p = Password::new(message).with_display_mode(PasswordDisplayMode::Masked);
    if !confirm {
        p = p.without_confirmation();
    }
    if !allow_empty {
        p = p.with_validator(|s: &str| {
            Ok(if s.is_empty() {
                Validation::Invalid("A password is required.".into())
            } else {
                Validation::Valid
            })
        });
    }
    answer(p.prompt())
}

/// Pick one of `options`; returns its index.
pub fn select(message: &str, options: &[&str]) -> Answer<usize> {
    select_from(message, options, 0)
}

/// Pick one of `options`, starting at `start`; returns its index.
pub fn select_from(message: &str, options: &[&str], start: usize) -> Answer<usize> {
    answer(
        Select::new(message, options.to_vec())
            .with_page_size(options.len().max(1))
            .with_starting_cursor(start.min(options.len().saturating_sub(1)))
            .raw_prompt()
            .map(|o| o.index),
    )
}

/// Tick any of `options` (none at first); returns their indexes.
#[cfg(windows)]
pub fn select_many(message: &str, options: Vec<String>) -> Answer<Vec<usize>> {
    answer(
        inquire::MultiSelect::new(message, options)
            .with_help_message("Space ticks one, Enter goes on")
            .raw_prompt()
            .map(|picked| picked.into_iter().map(|o| o.index).collect()),
    )
}
