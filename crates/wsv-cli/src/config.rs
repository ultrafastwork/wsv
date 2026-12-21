//! `wsv config mysql-password | document-root | ca`, and the MySQL root
//! password lookup the site commands share.

use crate::cli::ConfigCommand;
use crate::output::{CliReporter, DIM, GREEN, Out, YELLOW};
use crate::prompt::{self, Cancelled};
use anstream::{eprintln, println};
use serde::Serialize;
use std::io::BufRead;
use std::path::Path;
use std::process::ExitCode;
use wsv_core::certs;
use wsv_core::config::{DOCUMENT_ROOT_VAR, Origin};
use wsv_core::fsutil;
use wsv_core::secrets::{self, MYSQL_ROOT_ENV, Source};
use wsv_core::service::mysql_client as sql;
use wsv_core::site::root;
use wsv_core::{Config, Error, Reporter};

/// The MySQL root password: flag, environment, credential store, else a
/// prompt (offering to save it). `Ok(Err(Cancelled))` if the user backed out.
pub fn root_password(
    cfg: &Config,
    out: Out,
    flag: Option<&str>,
    r: &CliReporter,
) -> Result<Result<String, Cancelled>, Error> {
    if let Some((pw, source)) = secrets::resolve_mysql_root(cfg, flag) {
        if source == Source::Flag {
            r.warn(&format!(
                "--db-root-password is visible to other programs; prefer {MYSQL_ROOT_ENV} or: wsv config mysql-password"
            ));
        }
        return Ok(Ok(pw));
    }
    if !prompt::interactive(out) {
        return Err(prompt::not_interactive(
            "The MySQL root password is needed",
            &format!("Store it with `wsv config mysql-password`, or set {MYSQL_ROOT_ENV}."),
        ));
    }
    let Ok(pw) = prompt::password("MySQL root password", false, true) else {
        return Ok(Err(Cancelled));
    };
    if let Ok(true) = prompt::confirm("Save it in the OS credential store for next time?", true) {
        match secrets::store_password(cfg, &pw) {
            Ok(()) => eprintln!("{GREEN}✓{GREEN:#} Password saved."),
            Err(e) => r.warn(&e.message),
        }
    }
    Ok(Ok(pw))
}

/// `wsv config ca [--trust | --untrust]`: show the CA, or change its trust.
fn ca(cfg: &Config, out: Out, trust: bool, untrust: bool) -> ExitCode {
    #[derive(Serialize)]
    struct Report<'a> {
        ok: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        ca: Option<&'a certs::CaStatus>,
        #[serde(skip_serializing_if = "Option::is_none")]
        result: Option<&'a certs::TrustReport>,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<&'a Error>,
    }
    let fail = |e: &Error| {
        out.print_json(&Report {
            ok: false,
            ca: None,
            result: None,
            error: Some(e),
        });
        out.error("", e);
        ExitCode::FAILURE
    };
    let result = if trust {
        match certs::trust_ca(cfg) {
            Ok(r) => Some(r),
            Err(e) => return fail(&e),
        }
    } else if untrust {
        match certs::untrust_ca(cfg) {
            Ok(r) => Some(r),
            Err(e) => return fail(&e),
        }
    } else {
        None
    };
    let status = match certs::ca_status(cfg) {
        Ok(s) => s,
        Err(e) => return fail(&e),
    };
    let ok = result.as_ref().is_none_or(certs::TrustReport::ok);
    out.print_json(&Report {
        ok,
        ca: Some(&status),
        result: result.as_ref(),
        error: None,
    });
    if out.human() {
        if let Some(r) = &result {
            let sym = if ok {
                format!("{GREEN}✓{GREEN:#}")
            } else {
                format!("{YELLOW}!{YELLOW:#}")
            };
            if r.created {
                println!("{GREEN}✓{GREEN:#} Made a new local certificate authority.");
            }
            println!("{sym} {}", r.message);
        }
        let row = |k: &str, v: &str| println!("  {DIM}{k:<9}{DIM:#} {v}");
        if status.exists {
            println!(
                "{}",
                status
                    .name
                    .as_deref()
                    .unwrap_or("Local certificate authority")
            );
            row(
                "Trusted",
                match status.trusted {
                    Some(true) => "yes",
                    Some(false) => "no (wsv config ca --trust)",
                    None => "unknown",
                },
            );
            row("Store", status.store);
            row("Expires", status.expires.as_deref().unwrap_or("unknown"));
            row("SHA-256", status.sha256.as_deref().unwrap_or_default());
            row("CA file", &status.cert.display().to_string());
            row(
                "Key",
                &format!("{} (only you may read it)", status.key.display()),
            );
            println!("  {DIM}{}{DIM:#}", wsv_core::platform::BROWSER_TRUST_NOTE);
        } else {
            println!(
                "{DIM}No local certificate authority yet: it is made with the first HTTPS site (wsv site create <name> --https), or with: wsv config ca --trust{DIM:#}"
            );
        }
    }
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// `wsv config document-root [<path> | --reset]`: show it, or change it.
fn document_root(cfg: &Config, out: Out, path: Option<&Path>, reset: bool) -> ExitCode {
    #[derive(Serialize)]
    struct Report<'a> {
        ok: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        document_root: Option<&'a root::RootInfo>,
        #[serde(skip_serializing_if = "Option::is_none")]
        change: Option<&'a root::RootChange>,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<&'a Error>,
    }
    let change = if path.is_some() || reset {
        match root::set(cfg, path) {
            Ok(c) => Some(c),
            Err(e) => {
                out.print_json(&Report {
                    ok: false,
                    document_root: None,
                    change: None,
                    error: Some(&e),
                });
                out.error("", &e);
                return ExitCode::FAILURE;
            }
        }
    } else {
        None
    };
    // As the next command will see it.
    let info = if change.as_ref().is_some_and(|c| !c.unchanged) {
        root::info(&Config::load())
    } else {
        root::info(cfg)
    };
    out.print_json(&Report {
        ok: true,
        document_root: Some(&info),
        change: change.as_ref(),
        error: None,
    });
    if !out.human() {
        return ExitCode::SUCCESS;
    }
    if let Some(c) = &change {
        if c.unchanged {
            println!("{DIM}•{DIM:#} {}", c.message);
        } else {
            println!("{GREEN}✓{GREEN:#} {}", c.message);
        }
        for note in root::notes(c) {
            println!("  {DIM}{note}{DIM:#}");
        }
        return ExitCode::SUCCESS;
    }
    let from = match info.origin {
        Origin::Default => "the default".to_owned(),
        Origin::EnvFile => format!("set in {}", fsutil::posix(&info.env_file)),
        Origin::Environment => {
            format!("set by the {DOCUMENT_ROOT_VAR} environment variable, which wins over .env")
        }
    };
    let missing = if info.exists {
        String::new()
    } else {
        format!(" {YELLOW}(missing: made with the first site){YELLOW:#}")
    };
    println!("{}{missing}", fsutil::posix(&info.path));
    println!("  {DIM}{from}{DIM:#}");
    if info.origin != Origin::Environment {
        println!(
            "  {DIM}Change it with: wsv config document-root <folder> (or --reset for {}){DIM:#}",
            fsutil::posix(&info.default)
        );
    }
    ExitCode::SUCCESS
}

pub fn run(cmd: ConfigCommand, cfg: &Config, out: Out) -> ExitCode {
    match cmd {
        ConfigCommand::Ca { trust, untrust } => ca(cfg, out, trust, untrust),
        ConfigCommand::DocumentRoot { path, reset } => {
            document_root(cfg, out, path.as_deref(), reset)
        }
        ConfigCommand::MysqlPassword {
            delete,
            password_stdin,
            yes,
        } => {
            let result = if delete {
                delete_password(cfg, out, yes)
            } else {
                set_password(cfg, out, password_stdin, yes)
            };
            #[derive(Serialize)]
            struct Report<'a> {
                ok: bool,
                #[serde(skip_serializing_if = "Option::is_none")]
                result: Option<&'a str>,
                #[serde(skip_serializing_if = "Option::is_none")]
                message: Option<&'a str>,
                #[serde(skip_serializing_if = "Option::is_none")]
                error: Option<&'a Error>,
            }
            match result {
                Ok((code, message)) => {
                    out.print_json(&Report {
                        ok: true,
                        result: Some(code),
                        message: Some(&message),
                        error: None,
                    });
                    if out.human() {
                        let sym = if matches!(code, "stored" | "deleted") {
                            format!("{GREEN}✓{GREEN:#}")
                        } else {
                            format!("{DIM}•{DIM:#}")
                        };
                        println!("{sym} {message}");
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    out.print_json(&Report {
                        ok: false,
                        result: None,
                        message: None,
                        error: Some(&e),
                    });
                    out.error("", &e);
                    ExitCode::FAILURE
                }
            }
        }
    }
}

type Done = (&'static str, String);

/// Ask a yes/no question, or use `-y`; never prompt when not interactive.
fn confirmed(out: Out, yes: bool, question: &str, default: bool, fix: &str) -> Result<bool, Error> {
    if yes {
        return Ok(true);
    }
    if !prompt::interactive(out) {
        return Err(prompt::not_interactive(question.trim_end_matches('?'), fix));
    }
    Ok(prompt::confirm(question, default).unwrap_or(false))
}

fn delete_password(cfg: &Config, out: Out, yes: bool) -> Result<Done, Error> {
    if secrets::stored_password(cfg)?.is_none() {
        return Ok(("not_stored", "No stored MySQL root password found.".into()));
    }
    if !confirmed(
        out,
        yes,
        "Delete the stored MySQL root password?",
        false,
        "Confirm with: wsv config mysql-password --delete -y",
    )? {
        return Ok(("cancelled", "Deletion cancelled.".into()));
    }
    Ok(if secrets::delete_password(cfg)? {
        (
            "deleted",
            "MySQL root password deleted from the OS credential store.".into(),
        )
    } else {
        ("not_stored", "No stored MySQL root password found.".into())
    })
}

fn set_password(cfg: &Config, out: Out, from_stdin: bool, yes: bool) -> Result<Done, Error> {
    let r = CliReporter::new(out);
    if secrets::stored_password(cfg)?.is_some() {
        r.warn("A MySQL root password is already stored.");
        if !confirmed(
            out,
            yes,
            "Overwrite it?",
            false,
            "Confirm with -y: wsv config mysql-password --password-stdin -y",
        )? {
            return Ok(("unchanged", "Password not changed.".into()));
        }
    }
    let new = if from_stdin {
        let mut line = String::new();
        std::io::stdin()
            .lock()
            .read_line(&mut line)
            .map_err(|e| Error::new(format!("Could not read the password from stdin: {e}")))?;
        line.trim_end_matches(['\r', '\n']).to_owned()
    } else {
        if !prompt::interactive(out) {
            return Err(prompt::not_interactive(
                "The new password must be typed",
                "Pipe it in: ... | wsv config mysql-password --password-stdin -y",
            ));
        }
        match prompt::password("MySQL root password to store", true, true) {
            Ok(p) => p,
            Err(Cancelled) => return Ok(("cancelled", "Operation cancelled.".into())),
        }
    };
    if !sync_server_password(cfg, out, &new, yes, &r)? {
        return Ok(("unchanged", "Password not changed or saved.".into()));
    }
    secrets::store_password(cfg, &new)?;
    Ok((
        "stored",
        "MySQL root password stored in the OS credential store; wsv uses it automatically.".into(),
    ))
}

/// Make the MySQL server's root password `new` (saving alone changes
/// nothing in MySQL). `Ok(true)`: fine to save it.
fn sync_server_password(
    cfg: &Config,
    out: Out,
    new: &str,
    yes: bool,
    r: &CliReporter,
) -> Result<bool, Error> {
    if !secrets::mysql_running(cfg)? {
        r.warn("MySQL is not running, so the password can't be checked or applied to MySQL.");
        return confirmed(
            out,
            yes,
            "Save it anyway (wsv uses it once MySQL runs)?",
            true,
            "Start MySQL first (wsv stack start mysql), or confirm with -y.",
        );
    }
    if sql::test_connection(cfg, new).is_ok() {
        if out.human() {
            eprintln!("{GREEN}✓{GREEN:#} Verified: MySQL accepts this root password.");
        }
        return Ok(true);
    }
    // The current root password: stored, from the environment, or empty.
    let mut current = secrets::current_mysql_root(cfg);
    if current.is_none() {
        if !prompt::interactive(out) {
            return Err(Error::new(
                "MySQL rejects this password, and the current root password is unknown.",
            )
            .hint(format!(
                "Set the current one in {MYSQL_ROOT_ENV} and retry."
            )));
        }
        let Ok(entered) = prompt::password("The CURRENT MySQL root password", false, true) else {
            return Ok(false);
        };
        sql::test_connection(cfg, &entered)?;
        current = Some(entered);
    }
    if out.human() {
        eprintln!("{YELLOW}!{YELLOW:#} MySQL's root password is different.");
    }
    if !confirmed(
        out,
        yes,
        "Change MySQL's root password to the new one?",
        true,
        "Confirm with -y.",
    )? {
        return Ok(false);
    }
    sql::set_root_password(cfg, current.as_deref().unwrap_or_default(), new)?;
    r.step("MySQL root password changed");
    Ok(true)
}
