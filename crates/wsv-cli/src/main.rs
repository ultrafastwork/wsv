//! `wsv`: the command-line front end. All logic lives in `wsv-core`; this
//! crate parses arguments, asks questions and formats output.

mod cli;
mod config;
mod menu;
mod output;
mod prompt;
mod self_update;
mod site;
mod stack;
mod supervisor;
mod uninstall;

use clap::{CommandFactory, Parser};
use cli::{Cli, Command, CompletionShell};
use output::Out;
use std::process::ExitCode;
use wsv_core::Config;
use wsv_core::internal;

fn main() -> ExitCode {
    // `php-watchdog` / `hosts-helper` / `wsvd`: started by wsv itself, never by users.
    if let Some(code) = internal::dispatch() {
        return ExitCode::from(u8::try_from(code).unwrap_or(1));
    }
    let cli = Cli::parse();
    let out = Out {
        json: cli.global.json,
        verbose: cli.global.verbose,
        quiet: cli.global.quiet,
    };
    let Some(command) = cli.command else {
        if prompt::interactive(out) {
            return menu::run(&Config::load(), out);
        }
        let _ = Cli::command().print_help();
        return ExitCode::from(2);
    };
    match command {
        Command::Stack(cmd) => stack::run(cmd, &Config::load(), out),
        Command::Site(cmd) => site::run(cmd, &Config::load(), out),
        Command::Config(cmd) => config::run(cmd, &Config::load(), out),
        Command::Supervisor(cmd) => supervisor::run(cmd, &Config::load(), out),
        Command::SelfUpdate(args) => self_update::run(&args, &Config::load(), out),
        Command::Uninstall(args) => uninstall::run(&args, &Config::load(), out),
        Command::Completions { shell } => {
            let shell = match shell {
                CompletionShell::Pwsh => clap_complete::Shell::PowerShell,
                CompletionShell::Bash => clap_complete::Shell::Bash,
                CompletionShell::Zsh => clap_complete::Shell::Zsh,
                CompletionShell::Fish => clap_complete::Shell::Fish,
            };
            clap_complete::generate(shell, &mut Cli::command(), "wsv", &mut std::io::stdout());
            ExitCode::SUCCESS
        }
    }
}
