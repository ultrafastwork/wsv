//! `wsv` with no arguments in a terminal: a menu over the same commands.
//! Reference: `src/menus/*`.

use crate::cli::{
    ConfigCommand, SiteCommand, SiteCreateArgs, SiteDeleteArgs, SiteHttpsArgs, SitePhpArgs,
    StackCommand, SupervisorCommand,
};
use crate::output::{DIM, Out};
use crate::prompt;
use anstream::eprintln;
use std::process::ExitCode;
use wsv_core::{Config, ServiceKind};

const BACK: &str = "← Back";

pub fn run(cfg: &Config, out: Out) -> ExitCode {
    let mut current = cfg.clone();
    let mut last = ExitCode::SUCCESS;
    let main = [
        "Stack management",
        "Site management",
        "Supervisor (keep services running)",
        "MySQL root password",
        "Document root (where sites go)",
        "Exit",
    ];
    while let Ok(choice) = prompt::select("What would you like to do?", &main) {
        let cfg = &current;
        let code = match choice {
            0 => stack_menu(cfg, out),
            1 => site_menu(cfg, out),
            2 => supervisor_menu(cfg, out),
            3 => Some(crate::config::run(
                ConfigCommand::MysqlPassword {
                    delete: false,
                    password_stdin: false,
                    yes: false,
                },
                cfg,
                out,
            )),
            4 => {
                let code = document_root_menu(cfg, out);
                // The rest of the menu works in the new one.
                current = Config::load();
                code
            }
            _ => break,
        };
        if let Some(code) = code {
            last = code;
            eprintln!();
        }
    }
    eprintln!("{DIM}Goodbye!{DIM:#}");
    last
}

/// Pick a service, optionally with "All services" first.
fn pick_service(message: &str, with_all: bool) -> Option<Option<ServiceKind>> {
    let mut options = Vec::new();
    if with_all {
        options.push("All services");
    }
    options.extend(ServiceKind::ALL.map(ServiceKind::display_name));
    options.push(BACK);
    let i = prompt::select(message, &options).ok()?;
    let i = if with_all {
        if i == 0 {
            return Some(None);
        }
        i - 1
    } else {
        i
    };
    ServiceKind::ALL.get(i).map(|&k| Some(k))
}

fn stack_menu(cfg: &Config, out: Out) -> Option<ExitCode> {
    let choice = prompt::select(
        "Stack management",
        &[
            "Check status",
            "Start services",
            "Stop services",
            "Restart a service",
            "List versions",
            BACK,
        ],
    )
    .ok()?;
    let cmd = match choice {
        0 => StackCommand::Status {
            service: pick_service("Status of", true)?,
        },
        1 => StackCommand::Start {
            service: pick_service("Start", true)?,
        },
        2 => StackCommand::Stop {
            service: pick_service("Stop", true)?,
        },
        3 => StackCommand::Restart {
            service: pick_service("Restart", false)??,
        },
        4 => StackCommand::List { stack: None },
        _ => return None,
    };
    Some(crate::stack::run(cmd, cfg, out))
}

/// Show the document root, then offer to change it.
fn document_root_menu(cfg: &Config, out: Out) -> Option<ExitCode> {
    let show =
        |path, reset| crate::config::run(ConfigCommand::DocumentRoot { path, reset }, cfg, out);
    let shown = show(None, false);
    if cfg.document_root_origin == wsv_core::config::Origin::Environment {
        return Some(shown);
    }
    let choice = prompt::select(
        "Change it?",
        &["Choose another folder", "Back to the default", BACK],
    )
    .ok()?;
    match choice {
        0 => {
            let current = wsv_core::fsutil::posix(&cfg.document_root);
            let path = prompt::text("New document root (made if missing)", Some(&current), |s| {
                if s.trim().is_empty() {
                    Err("Type a folder, e.g. D:/sites".into())
                } else {
                    Ok(())
                }
            })
            .ok()?;
            Some(show(Some(path.trim().into()), false))
        }
        1 => Some(show(None, true)),
        _ => None,
    }
}

fn supervisor_menu(cfg: &Config, out: Out) -> Option<ExitCode> {
    let choice = prompt::select(
        "Supervisor (wsvd)",
        &[
            "Status",
            "Start",
            "Stop",
            "Always start it (enable)",
            "Don't start it by itself (disable)",
            BACK,
        ],
    )
    .ok()?;
    let cmd = match choice {
        0 => SupervisorCommand::Status,
        1 => SupervisorCommand::Start,
        2 => SupervisorCommand::Stop,
        3 => SupervisorCommand::Enable,
        4 => SupervisorCommand::Disable,
        _ => return None,
    };
    Some(crate::supervisor::run(cmd, cfg, out))
}

fn site_menu(cfg: &Config, out: Out) -> Option<ExitCode> {
    let choice = prompt::select(
        "Site management",
        &[
            "List sites",
            "Show site details",
            "Create site",
            "Delete site",
            "Turn HTTPS on or off",
            "Change a site's PHP version",
            "WordPress releases",
            "Local certificate authority (HTTPS)",
            BACK,
        ],
    )
    .ok()?;
    // Names are asked for by the commands themselves.
    let cmd = match choice {
        0 => SiteCommand::List,
        1 => SiteCommand::Info { name: None },
        2 => SiteCommand::Create(Box::new(SiteCreateArgs {
            name: None,
            db_root_password: None,
            from: None,
            sql: None,
            wp_version: None,
            file_access: None,
            path: None,
            domain: None,
            https: false,
            php: None,
            title: None,
            admin_user: None,
            admin_password: None,
            admin_email: None,
            skip_install: false,
            skip_hosts: false,
            yes: false,
        })),
        3 => SiteCommand::Delete(SiteDeleteArgs {
            name: None,
            db_root_password: None,
            skip_hosts: false,
            yes: false,
        }),
        4 => SiteCommand::Https(SiteHttpsArgs {
            name: None,
            state: None,
            db_root_password: None,
        }),
        5 => SiteCommand::Php(SitePhpArgs {
            name: None,
            version: None,
        }),
        6 => SiteCommand::WpVersions,
        7 => {
            return Some(crate::config::run(
                ConfigCommand::Ca {
                    trust: false,
                    untrust: false,
                },
                cfg,
                out,
            ));
        }
        _ => return None,
    };
    Some(crate::site::run(cmd, cfg, out))
}
