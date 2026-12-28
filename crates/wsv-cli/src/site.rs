//! `wsv site list|info|create|delete`: questions first, then one call into
//! `wsv_core::site`, then the result (text or `--json`).

use crate::cli::{SiteCommand, SiteCreateArgs, SiteDeleteArgs, SiteHttpsArgs, SitePhpArgs};
use crate::config::root_password;
use crate::output::{BOLD, CYAN, CliReporter, DIM, GREEN, Out, YELLOW};
use crate::prompt::{self, Cancelled};
use anstream::{eprintln, println};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;
use wsv_core::certs::TrustReport;
use wsv_core::fsutil;
use wsv_core::hosts::{self, Action};
use wsv_core::service::php_pool::{self, Minor};
use wsv_core::site::{
    self, ADMIN_PASSWORD_ENV, CreateOptions, CreateReport, DEFAULT_ADMIN_EMAIL, DEFAULT_ADMIN_USER,
    DeletePlan, DeleteReport, FileAccess, FolderOrigin, HostsMode, HttpsReport, InstallOptions,
    PhpReport, Placement, SourceCheck, SourceOptions, wordpress,
};
use wsv_core::{Config, Error, Reporter};

pub fn run(cmd: SiteCommand, cfg: &Config, out: Out) -> ExitCode {
    match cmd {
        SiteCommand::List => list(cfg, out),
        SiteCommand::Info { name } => info(cfg, out, name),
        SiteCommand::Create(args) => create(cfg, out, *args),
        SiteCommand::Delete(args) => delete(cfg, out, args),
        SiteCommand::Https(args) => https(cfg, out, args),
        SiteCommand::Php(args) => php(cfg, out, args),
        SiteCommand::WpVersions => wp_versions(out),
    }
}

fn wp_versions(out: Out) -> ExitCode {
    let releases = match wordpress::releases() {
        Ok(r) => r,
        Err(e) => return fail(out, &e),
    };
    #[derive(Serialize)]
    struct Report<'a> {
        ok: bool,
        releases: &'a [wordpress::Release],
    }
    out.print_json(&Report {
        ok: true,
        releases: &releases,
    });
    if out.human() {
        for r in &releases {
            if r.latest {
                println!(
                    "{GREEN}*{GREEN:#} {BOLD}{}{BOLD:#}  {DIM}latest{DIM:#}",
                    r.version
                );
            } else {
                println!("  {}", r.version);
            }
        }
        println!(
            "{DIM}Install one: wsv site create <name> --wp-version <version> (a branch like 7.0 works too){DIM:#}"
        );
    }
    ExitCode::SUCCESS
}

#[derive(Serialize)]
struct Failure<'a> {
    ok: bool,
    error: &'a Error,
}

fn fail(out: Out, e: &Error) -> ExitCode {
    out.print_json(&Failure {
        ok: false,
        error: e,
    });
    out.error("", e);
    ExitCode::FAILURE
}

/// A run the user stopped at a prompt: not an error.
fn cancelled(out: Out) -> ExitCode {
    if out.human() {
        eprintln!("{DIM}Cancelled; nothing was changed.{DIM:#}");
    }
    ExitCode::SUCCESS
}

/// The site name from the command line, or asked for.
fn site_name(out: Out, given: Option<String>, for_create: bool) -> Result<Option<String>, Error> {
    if let Some(n) = given {
        return Ok(Some(n));
    }
    if !prompt::interactive(out) {
        return Err(prompt::not_interactive(
            "A site name is required",
            "Pass it as an argument, e.g. wsv site info my-site",
        ));
    }
    let validate: fn(&str) -> Result<(), String> = if for_create {
        |s| site::slug(s).map(drop).map_err(|e| e.message)
    } else {
        |s| site::validate_name(s, false).map_err(|e| e.message)
    };
    Ok(prompt::text("Site name", None, validate).ok())
}

// ---------------------------------------------------------------------------
// list / info

fn list(cfg: &Config, out: Out) -> ExitCode {
    let list = match site::list(cfg) {
        Ok(l) => l,
        Err(e) => return fail(out, &e),
    };
    #[derive(Serialize)]
    struct Report<'a> {
        ok: bool,
        #[serde(flatten)]
        list: &'a site::SiteList,
    }
    out.print_json(&Report {
        ok: true,
        list: &list,
    });
    if !out.human() {
        return ExitCode::SUCCESS;
    }
    for p in &list.problems {
        eprintln!("{YELLOW}!{YELLOW:#} {p}");
    }
    let root = list.document_root.display();
    if list.sites.is_empty() {
        if list.document_root_exists {
            println!("{DIM}No sites yet. New ones go in {root}.{DIM:#}");
        } else {
            println!("{DIM}No sites yet: {root} does not exist.{DIM:#}");
        }
    } else {
        let width = list.sites.iter().map(|s| s.name.len()).max().unwrap_or(0);
        let url_width = list.sites.iter().map(|s| s.url.len()).max().unwrap_or(0);
        let php_width = list
            .sites
            .iter()
            .filter_map(|s| s.php.map(|m| format!("PHP {m}").len()))
            .max()
            .unwrap_or(0);
        for s in &list.sites {
            let (dot, missing) = if s.exists {
                (format!("{GREEN}•{GREEN:#}"), "")
            } else {
                (format!("{YELLOW}!{YELLOW:#}"), "  (folder missing)")
            };
            // The folder with -v, or when it isn't in the document root.
            let path =
                if out.verbose || !wsv_core::fsutil::same_or_inside(&s.path, &list.document_root) {
                    format!("  {}", fsutil::posix(&s.path))
                } else {
                    String::new()
                };
            // A column with the PHP version of sites pinned to one (yellow:
            // not installed), when any is.
            let php = if php_width == 0 {
                String::new()
            } else {
                let text = s.php.map(|m| format!("PHP {m}")).unwrap_or_default();
                let style = if s.php.is_some() && s.php_version.is_none() {
                    YELLOW
                } else {
                    CYAN
                };
                format!("{style}{text:<php_width$}{style:#}  ")
            };
            println!(
                "{dot} {BOLD}{:<width$}{BOLD:#}  {:<9}  {php}{DIM}{:<url_width$}{path}{missing}{DIM:#}",
                s.name,
                s.kind.label().split('/').next().unwrap_or_default(),
                s.url
            );
        }
        if out.verbose {
            println!(
                "{DIM}{} site(s); document root {root}{DIM:#}",
                list.sites.len()
            );
        }
    }
    ExitCode::SUCCESS
}

fn info(cfg: &Config, out: Out, name: Option<String>) -> ExitCode {
    let name = match site_name(out, name, false) {
        Ok(Some(n)) => n,
        Ok(None) => return cancelled(out),
        Err(e) => return fail(out, &e),
    };
    let d = match site::info(cfg, &name) {
        Ok(d) => d,
        Err(e) => return fail(out, &e),
    };
    #[derive(Serialize)]
    struct Report<'a> {
        ok: bool,
        site: &'a site::SiteDetails,
    }
    out.print_json(&Report { ok: true, site: &d });
    if !out.human() {
        return ExitCode::SUCCESS;
    }
    let row = |k: &str, v: &str| println!("  {DIM}{k:<13}{DIM:#} {v}");
    println!("{BOLD}{}{BOLD:#}  {DIM}{}{DIM:#}", d.name, d.kind.label());
    row("URL", &d.url);
    row(
        "HTTPS",
        &match (&d.certificate, d.https) {
            (Some(c), _) => format!("on, certificate {}", c.display()),
            (None, true) => "on, but its certificate is missing (Nginx renews it on start)".into(),
            (None, false) => format!("off (turn on: wsv site https {} on)", d.name),
        },
    );
    if let Some(t) = &d.title {
        row("Title", t);
    }
    let folder_note = match (d.exists, d.folder) {
        (false, _) => " (missing)",
        (true, Some(FolderOrigin::Existing)) => " (your folder: kept when the site is deleted)",
        _ => "",
    };
    row("Path", &format!("{}{folder_note}", d.path.display()));
    if let Some(c) = d.created_at {
        row("Created", &wsv_core::fsutil::local_datetime(c));
    }
    if let Some(m) = d.modified_at {
        row("Modified", &wsv_core::fsutil::local_datetime(m));
    }
    row("DB name", &format!("{} (expected)", d.db_name));
    row("DB user", &format!("{} (expected)", d.db_user));
    row(
        "Nginx config",
        d.nginx_config.as_deref().unwrap_or("not found"),
    );
    if let Some(v) = &d.wordpress_version {
        row("WordPress", v);
    }
    row(
        "PHP",
        &format!(
            "{}  {DIM}({}){DIM:#}",
            php_label(d.php, d.php_version.as_deref()),
            match d.php {
                Some(_) => format!("follow the active one: wsv site php {} default", d.name),
                None => format!("pin one: wsv site php {} <version>", d.name),
            }
        ),
    );
    row("File access", d.file_access.label());
    row(
        "Record",
        &d.record.as_ref().map_or_else(
            || "none (made before wsv kept records)".to_owned(),
            |r| r.display().to_string(),
        ),
    );
    row(
        "Hosts entry",
        match d.hosts_entry {
            Some(true) => "yes",
            Some(false) => "missing",
            None => "unknown (hosts file unreadable)",
        },
    );
    match (&d.nginx_config_content, out.verbose) {
        (Some(content), true) => {
            println!();
            for line in content.lines() {
                println!("  {DIM}{line}{DIM:#}");
            }
        }
        (Some(_), false) => println!("  {DIM}(-v shows the Nginx config){DIM:#}"),
        _ => {}
    }
    ExitCode::SUCCESS
}

// ---------------------------------------------------------------------------
// hosts handling

/// How to treat the hosts file, asking (once, up front) only when editing it
/// would need administrator rights.
fn hosts_mode(
    cfg: &Config,
    out: Out,
    host: &str,
    action: Action,
    skip: bool,
    yes: bool,
) -> Result<HostsMode, Cancelled> {
    if skip {
        return Ok(HostsMode::Skip);
    }
    if yes || !hosts::needs_elevation(cfg, host, action) {
        return Ok(HostsMode::Edit { elevate: true });
    }
    if !prompt::interactive(out) {
        // Never prompt: leave the file alone and say how to fix it.
        return Ok(HostsMode::Edit { elevate: false });
    }
    let verb = match action {
        Action::Add => "add",
        Action::Remove => "remove",
    };
    eprintln!("{YELLOW}!{YELLOW:#} Administrator rights are needed to {verb} the hosts entry.");
    let choice = prompt::select(
        "How should the hosts file be handled?",
        &[
            "Run with elevated privileges (UAC prompt)",
            "Copy the entry to the clipboard to edit it by hand",
            "Skip the hosts file (show manual instructions)",
        ],
    )?;
    let entry = hosts::entry(host);
    let file = hosts::hosts_path(cfg);
    Ok(match choice {
        0 => HostsMode::Edit { elevate: true },
        1 => {
            if wsv_core::platform::copy_to_clipboard(&entry) {
                eprintln!("  Copied to the clipboard: {entry}");
            }
            eprintln!(
                "  Open {} as administrator and {verb} the line: {entry}",
                file.display()
            );
            HostsMode::Skip
        }
        _ => {
            eprintln!(
                "  Manually: open {} as administrator, {verb} the line `{entry}`, save.",
                file.display()
            );
            HostsMode::Skip
        }
    })
}

// ---------------------------------------------------------------------------
// create

/// What the site starts from: `--from`/`--sql`, or (if allowed and no
/// installer flag says otherwise) asked. `None`: a new WordPress.
fn start_from(
    out: Out,
    args: &SiteCreateArgs,
) -> Result<Result<Option<(SourceOptions, SourceCheck)>, Cancelled>, Error> {
    if let Some(from) = &args.from {
        let src = SourceOptions {
            from: from.clone(),
            sql: args.sql.clone(),
        };
        let check = site::check_source(&src)?;
        return Ok(Ok(Some((src, check))));
    }
    let installer_flags = args.wp_version.is_some()
        || args.title.is_some()
        || args.admin_user.is_some()
        || args.admin_password.is_some()
        || args.admin_email.is_some()
        || args.skip_install;
    if args.yes || installer_flags || !prompt::interactive(out) {
        return Ok(Ok(None));
    }
    let warn = |e: &Error| {
        eprintln!("{YELLOW}!{YELLOW:#} {}", e.message);
        if let Some(h) = &e.hint {
            eprintln!("  {DIM}{h}{DIM:#}");
        }
    };
    Ok(
        (|| -> Result<Option<(SourceOptions, SourceCheck)>, Cancelled> {
            let choice = prompt::select(
                "Start from",
                &[
                    "A new WordPress (downloaded from wordpress.org)",
                    "An existing WordPress folder (copied; the original isn't changed)",
                    "A backup: zip, .tar.gz or .tar.xz of the files plus a .sql dump",
                    "An All-in-One WP Migration backup (.wpress)",
                ],
            )?;
            if choice == 0 {
                return Ok(None);
            }
            let label = match choice {
                1 => "WordPress folder",
                2 => "Backup file",
                _ => ".wpress file",
            };
            loop {
                let from = PathBuf::from(prompt::text(label, None, non_empty)?.trim());
                let mut src = SourceOptions { from, sql: None };
                match site::check_source(&src) {
                    Ok(check) => return Ok(Some((src, check))),
                    // WordPress is there, the dump isn't (or isn't clear): name it.
                    Err(e) if e.message.contains("database dump") => {
                        warn(&e);
                        loop {
                            let sql =
                                prompt::text("Database dump (.sql or .sql.gz)", None, non_empty)?;
                            src.sql = Some(PathBuf::from(sql.trim()));
                            match site::check_source(&src) {
                                Ok(check) => return Ok(Some((src, check))),
                                Err(e) => warn(&e),
                            }
                        }
                    }
                    Err(e) => warn(&e),
                }
            }
        })(),
    )
}

/// The WordPress release and file access from flags or (if allowed) prompts.
/// A started-from site keeps its own release: only file access is asked.
fn wp_choices(
    out: Out,
    args: &SiteCreateArgs,
    imported: bool,
) -> Result<(String, FileAccess), Cancelled> {
    let ask = !args.yes && prompt::interactive(out);
    let version = match &args.wp_version {
        Some(v) => v.clone(),
        None if imported => wordpress::LATEST.to_owned(),
        None if ask => prompt::text(
            "WordPress version (latest, a branch like 7.0, or a release)",
            Some(wordpress::LATEST),
            |s| wordpress::validate_version(s.trim()).map_err(|e| e.message),
        )?
        .trim()
        .to_owned(),
        None => wordpress::LATEST.to_owned(),
    };
    let access = match args.file_access.as_deref() {
        Some(a) => a.parse().unwrap_or_default(),
        None if ask => {
            let choices = [FileAccess::All, FileAccess::Site];
            let labels = [
                "All files",
                "Site folder only (PHP open_basedir: the site and temp folders)",
            ];
            choices[prompt::select("What may PHP open?", &labels)?]
        }
        None => FileAccess::All,
    };
    Ok((version, access))
}

fn non_empty(s: &str) -> Result<(), String> {
    if s.trim().is_empty() {
        Err("This can't be empty".into())
    } else {
        Ok(())
    }
}

/// Ask until `check` accepts the answer (or the user cancels).
fn ask_until<T>(
    message: &str,
    default: &str,
    syntax: fn(&str) -> Result<(), String>,
    check: impl Fn(&str) -> Result<T, Error>,
) -> Result<T, Cancelled> {
    loop {
        let answer = prompt::text(message, Some(default), syntax)?;
        match check(answer.trim()) {
            Ok(v) => return Ok(v),
            Err(e) => {
                eprintln!("{YELLOW}!{YELLOW:#} {}", e.message);
                if let Some(h) = e.hint {
                    eprintln!("  {DIM}{h}{DIM:#}");
                }
            }
        }
    }
}

/// Where a new site goes: folder and domain, HTTPS, PHP version.
type Placed = (Placement, bool, Option<Minor>);

/// `--php`, checked: a minor version that is installed here.
fn php_flag(cfg: &Config, given: Option<&str>) -> Result<Option<Minor>, Error> {
    let Some(given) = given else {
        return Ok(None);
    };
    let php = php_pool::parse_minor(given)?;
    php_pool::require_installed(&php_pool::Plan::load(cfg), php)?;
    Ok(Some(php))
}

/// Ask for a PHP version among the installed ones; `None`: the active one.
/// `current`: the pin now, preselected.
fn ask_php(
    choices: &[site::PhpChoice],
    current: Option<Minor>,
    message: &str,
) -> Result<Option<Minor>, Cancelled> {
    let active = choices.iter().find(|c| c.active);
    let mut labels = vec![match active {
        Some(a) => format!(
            "Default: the active version ({}), following it when it changes",
            a.version
        ),
        None => "Default: the active version".to_owned(),
    }];
    labels.extend(choices.iter().map(|c| {
        let note = if c.active { ", the active version" } else { "" };
        format!("PHP {} ({}{note})", c.php, c.version)
    }));
    let start = current
        .and_then(|m| choices.iter().position(|c| c.php == m))
        .map_or(0, |i| i + 1);
    let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
    let i = prompt::select_from(message, &refs, start)?;
    Ok((i > 0).then(|| choices[i - 1].php))
}

/// The site's folder, domain, HTTPS and PHP version from flags or (if
/// allowed, asked once whether to change them) prompts, checked with its
/// name: nothing is asked for a site that can't be made.
fn placement(
    cfg: &Config,
    out: Out,
    name: &str,
    args: &SiteCreateArgs,
    php: Option<Minor>,
) -> Result<Result<Placed, Cancelled>, Error> {
    let ask = !args.yes
        && prompt::interactive(out)
        && args.path.is_none()
        && args.domain.is_none()
        && args.php.is_none();
    if !ask {
        return site::preflight_create(cfg, name, args.path.as_deref(), args.domain.as_deref())
            .map(|p| Ok((p, args.https, php)));
    }
    let defaults = site::preflight_create(cfg, name, None, None)?;
    let choices = site::php_choices(cfg);
    let question = format!(
        "Folder {} at {}. Change the folder, domain, HTTPS or PHP version?",
        fsutil::posix(&defaults.path),
        site::site_url(&defaults.domain, args.https)
    );
    let asked = (|| -> Result<Placed, Cancelled> {
        if !prompt::confirm(&question, false)? {
            return Ok((defaults.clone(), args.https, None));
        }
        let (path, folder) = ask_until(
            "Site folder (a new or empty one)",
            &fsutil::posix(&defaults.path),
            non_empty,
            |s| site::place::check_path(cfg, name, Some(Path::new(s))),
        )?;
        // Checked as a whole: the default of a name like My_Blog is kept
        // as it always was, though a typed domain couldn't have "_".
        let domain = ask_until(
            "Domain (e.g. my-site.local or my-site.test)",
            &defaults.domain,
            non_empty,
            |s| {
                let given = (s != defaults.domain).then_some(s);
                site::place::check_domain(cfg, name, given)
            },
        )?;
        let https = args.https
            || prompt::confirm(
                "Serve it over HTTPS (a certificate from wsv's local CA, trusted on first use)?",
                false,
            )?;
        let php = if choices.len() > 1 {
            ask_php(&choices, None, "PHP version")?
        } else {
            None
        };
        Ok((
            Placement {
                path,
                domain,
                folder,
            },
            https,
            php,
        ))
    })();
    Ok(asked)
}

/// Installer details from flags, the environment and (if allowed) prompts.
/// `Ok(None)`: don't run the installer. An empty password: core generates one.
fn install_options(
    cfg: &Config,
    out: Out,
    typed_name: &str,
    args: &SiteCreateArgs,
    r: &CliReporter,
) -> Result<Option<InstallOptions>, Cancelled> {
    if args.skip_install {
        return Ok(None);
    }
    let env_password = cfg.var(ADMIN_PASSWORD_ENV).filter(|p| !p.is_empty());
    if args.admin_password.is_some() {
        r.warn(&format!(
            "--admin-password is visible to other programs; prefer the {ADMIN_PASSWORD_ENV} environment variable."
        ));
    }
    let password = args.admin_password.clone().or(env_password);
    if args.yes || !prompt::interactive(out) {
        return Ok(Some(InstallOptions {
            title: args.title.clone().unwrap_or_else(|| typed_name.to_owned()),
            admin_user: args
                .admin_user
                .clone()
                .unwrap_or_else(|| DEFAULT_ADMIN_USER.into()),
            admin_password: password.unwrap_or_default(),
            admin_email: args
                .admin_email
                .clone()
                .unwrap_or_else(|| DEFAULT_ADMIN_EMAIL.into()),
        }));
    }
    if !prompt::confirm("Run the WordPress installer now?", true)? {
        return Ok(None);
    }
    let title = match &args.title {
        Some(t) => t.clone(),
        None => prompt::text("Site title", Some(typed_name), |_| Ok(()))?,
    };
    let admin_user = match &args.admin_user {
        Some(u) => u.clone(),
        None => prompt::text("Admin username", Some(DEFAULT_ADMIN_USER), |s| {
            site::validate_admin_user(s).map_err(|e| e.message)
        })?,
    };
    let admin_password = match password {
        Some(p) => p,
        None => prompt::password("Admin password (empty: generate one)", true, true)?,
    };
    let admin_email = match &args.admin_email {
        Some(e) => e.clone(),
        None => prompt::text("Admin email", Some(DEFAULT_ADMIN_EMAIL), |s| {
            site::validate_email(s).map_err(|_| "Please enter a valid email".into())
        })?,
    };
    Ok(Some(InstallOptions {
        title,
        admin_user,
        admin_password,
        admin_email,
    }))
}

fn create(cfg: &Config, out: Out, args: SiteCreateArgs) -> ExitCode {
    let reporter = CliReporter::new(out);
    let typed = match site_name(out, args.name.clone(), true) {
        Ok(Some(n)) => n.trim().to_owned(),
        Ok(None) => return cancelled(out),
        Err(e) => return fail(out, &e),
    };
    let name = match site::slug(&typed) {
        Ok(n) => n,
        Err(e) => return fail(out, &e),
    };
    if name != typed && out.human() {
        eprintln!("{DIM}Site name: {name} (from \"{typed}\"){DIM:#}");
    }
    // Flag values first, before anything is asked or created.
    let checks = args
        .wp_version
        .as_deref()
        .map_or(Ok(()), wordpress::validate_version)
        .and_then(|()| {
            args.admin_email
                .as_deref()
                .map_or(Ok(()), site::validate_email)
        })
        .and_then(|()| {
            args.admin_user
                .as_deref()
                .map_or(Ok(()), site::validate_admin_user)
        });
    if let Err(e) = checks {
        return fail(out, &e);
    }
    let php = match php_flag(cfg, args.php.as_deref()) {
        Ok(p) => p,
        Err(e) => return fail(out, &e),
    };
    let source = match start_from(out, &args) {
        Ok(Ok(s)) => s,
        Ok(Err(Cancelled)) => return cancelled(out),
        Err(e) => return fail(out, &e),
    };
    if let Some((_, check)) = &source
        && out.human()
    {
        let dump = check.dump.as_deref().map_or_else(
            || "the .sql file inside, once extracted".to_owned(),
            fsutil::posix,
        );
        let wp = match (check.kind, &check.version) {
            (site::SourceKind::Wpress, Some(v)) => format!("; WordPress {v} is downloaded"),
            (site::SourceKind::Wpress, None) => "; the latest WordPress is downloaded".to_owned(),
            _ => String::new(),
        };
        eprintln!(
            "{DIM}Start from: {} {}; database dump: {dump}{wp}{DIM:#}",
            check.kind.label(),
            fsutil::posix(&check.path)
        );
    }
    let (place, https, php) = match placement(cfg, out, &name, &args, php) {
        Ok(Ok(p)) => p,
        Ok(Err(Cancelled)) => return cancelled(out),
        Err(e) => return fail(out, &e),
    };
    let t0 = Instant::now();
    let gathered = (|| -> Result<Result<CreateOptions, Cancelled>, Error> {
        let Ok(password) = root_password(cfg, out, args.db_root_password.as_deref(), &reporter)?
        else {
            return Ok(Err(Cancelled));
        };
        let hosts = match hosts_mode(
            cfg,
            out,
            &place.domain,
            Action::Add,
            args.skip_hosts,
            args.yes,
        ) {
            Ok(h) => h,
            Err(c) => return Ok(Err(c)),
        };
        let (wp_version, file_access) = match wp_choices(out, &args, source.is_some()) {
            Ok(c) => c,
            Err(c) => return Ok(Err(c)),
        };
        let install = if source.is_some() {
            None
        } else {
            match install_options(cfg, out, &typed, &args, &reporter) {
                Ok(i) => i,
                Err(c) => return Ok(Err(c)),
            }
        };
        Ok(Ok(CreateOptions {
            name: name.clone(),
            root_password: password,
            wp_version: source.is_none().then_some(wp_version),
            file_access,
            // Only what differs from the defaults (the default domain of a
            // name like My_Blog isn't one a user could type).
            path: (place.path != cfg.site_dir(&name)).then(|| place.path.clone()),
            domain: (place.domain != site::default_domain(&name)).then(|| place.domain.clone()),
            https,
            install,
            hosts,
            source: source.as_ref().map(|(s, _)| s.clone()),
            php,
        }))
    })();
    let opts = match gathered {
        Ok(Ok(o)) => o,
        Ok(Err(Cancelled)) => return cancelled(out),
        Err(e) => return fail(out, &e),
    };
    if out.human() {
        eprintln!(
            "{DIM}Creating {} in {}{DIM:#}",
            site::site_url(&place.domain, https),
            fsutil::posix(&place.path)
        );
        if https && certs_untrusted(cfg) {
            eprintln!(
                "{DIM}HTTPS: wsv adds its local certificate authority to {}; {}{DIM:#}",
                wsv_core::platform::TRUST_STORE,
                trust_prompt_note()
            );
        }
    }
    match site::create(cfg, &opts, &reporter) {
        Ok(report) => {
            #[derive(Serialize)]
            struct Report<'a> {
                ok: bool,
                site: &'a CreateReport,
                warnings: Vec<String>,
                elapsed_ms: u128,
            }
            out.print_json(&Report {
                ok: true,
                site: &report,
                warnings: reporter.take_warnings(),
                elapsed_ms: t0.elapsed().as_millis(),
            });
            if out.human() {
                print_created(&report, t0.elapsed().as_secs_f64());
            }
            ExitCode::SUCCESS
        }
        Err(e) => fail(out, &e),
    }
}

/// Whether trusting the CA is still to come (so the OS will ask).
fn certs_untrusted(cfg: &Config) -> bool {
    wsv_core::certs::ca_status(cfg).map_or(true, |s| s.trusted != Some(true))
}

/// What the OS asks when the CA is trusted.
fn trust_prompt_note() -> &'static str {
    if cfg!(windows) {
        "if Windows asks, choose Yes."
    } else if cfg!(target_os = "macos") {
        "macOS asks for your password."
    } else {
        "this needs sudo."
    }
}

/// The CA's outcome after a create or `site https on`: quiet when it was
/// already trusted.
fn print_ca(ca: &TrustReport) {
    if ca.created {
        println!("  {GREEN}✓{GREEN:#} Made wsv's local certificate authority.");
    }
    match ca.status {
        "already_trusted" => {}
        _ if ca.ok() => println!("  {GREEN}✓{GREEN:#} {}", ca.message),
        _ => println!(
            "  {YELLOW}!{YELLOW:#} {} Browsers warn about the site until it is trusted: wsv config ca --trust",
            ca.message
        ),
    }
}

/// "8.3.37 (pinned to 8.3)", "8.6.0 (the active version)".
fn php_label(pin: Option<Minor>, version: Option<&str>) -> String {
    match (pin, version) {
        (Some(m), Some(v)) => format!("{v} (pinned to {m})"),
        (Some(m), None) => {
            format!("{m}: not installed (wsv stack install php --version {m} --no-activate)")
        }
        (None, Some(v)) => format!("{v} (the active version)"),
        (None, None) => "the active version (none installed)".into(),
    }
}

fn print_created(r: &CreateReport, secs: f64) {
    println!(
        "{GREEN}✓{GREEN:#} Site {BOLD}{}{BOLD:#} created {DIM}({secs:.1}s){DIM:#}",
        r.name
    );
    let row = |k: &str, v: &str| println!("  {DIM}{k:<9}{DIM:#} {v}");
    row("URL", &r.url);
    if let Some(c) = &r.certificate {
        row("Cert", &c.display().to_string());
    }
    let picked = match r.folder {
        FolderOrigin::Created => "",
        FolderOrigin::Existing => " (your folder: kept when the site is deleted)",
    };
    row("Path", &format!("{}{picked}", r.path.display()));
    row("Database", &r.db_name);
    row("DB user", &r.db_user);
    row("DB pass", &r.db_password);
    if let Some(v) = &r.wordpress_version {
        let updates = if r.auto_update_core {
            ""
        } else {
            " (core auto-updates off)"
        };
        row("WordPress", &format!("{v}{updates}"));
    }
    row("PHP", &php_label(r.php, r.php_version.as_deref()));
    for line in &r.php_pools {
        println!("  {GREEN}✓{GREEN:#} {line}");
    }
    row("PHP files", r.file_access.label());
    if let Some(s) = &r.source {
        row(
            "From",
            &format!("{} {}", s.kind.label(), fsutil::posix(&s.from)),
        );
        row("Dump", &s.dump);
        let config = match s.config {
            "written" => "wp-config.php written from the sample",
            _ => "wp-config.php updated",
        };
        println!(
            "  {GREEN}✓{GREEN:#} Database imported: {} became {} in {} value(s); {config}.",
            s.old_url, r.url, s.stats.values_changed
        );
    }
    if let Some(u) = &r.admin_user {
        row("WP admin", u);
    }
    if let Some(p) = &r.admin_password {
        println!(
            "  {DIM}{:<9}{DIM:#} {p}  {YELLOW}(generated: save it, it isn't shown again){YELLOW:#}",
            "WP pass"
        );
    }
    let mark = |ok: bool| {
        if ok {
            format!("{GREEN}✓{GREEN:#}")
        } else {
            format!("{YELLOW}!{YELLOW:#}")
        }
    };
    println!(
        "  {} {}",
        mark(!matches!(
            r.hosts.status,
            "needs_admin" | "failed" | "skipped"
        )),
        r.hosts.message
    );
    println!(
        "  {} {}",
        mark(r.nginx.ok),
        r.nginx.message.lines().next().unwrap_or_default()
    );
    if let Some(ca) = &r.ca {
        print_ca(ca);
    }
    if let Some(note) = &r.install_note {
        println!("  {YELLOW}!{YELLOW:#} {note}");
    } else if r.installed {
        println!("  {GREEN}✓{GREEN:#} WordPress installed.");
    }
    println!("  {CYAN}next:{CYAN:#} {}", r.next_step);
}

// ---------------------------------------------------------------------------
// https on|off

fn https(cfg: &Config, out: Out, args: SiteHttpsArgs) -> ExitCode {
    let reporter = CliReporter::new(out);
    let name = match site_name(out, args.name.clone(), false) {
        Ok(Some(n)) => n,
        Ok(None) => return cancelled(out),
        Err(e) => return fail(out, &e),
    };
    let plan = match site::https_plan(cfg, &name) {
        Ok(p) => p,
        Err(e) => return fail(out, &e),
    };
    let on = match args.state.as_deref() {
        Some(s) => s == "on",
        None if prompt::interactive(out) => {
            let now = if plan.https { "on" } else { "off" };
            match prompt::select(
                &format!("HTTPS for {} (now {now})", plan.name),
                &[
                    "On: https:// (http:// redirects to it)",
                    "Off: plain http://",
                ],
            ) {
                Ok(i) => i == 0,
                Err(Cancelled) => return cancelled(out),
            }
        }
        None => {
            return fail(
                out,
                &prompt::not_interactive(
                    "Say whether HTTPS goes on or off",
                    &format!("wsv site https {name} on (or off)"),
                ),
            );
        }
    };
    let t0 = Instant::now();
    // The root password only for a WordPress site that actually changes.
    let password = if plan.wordpress && plan.https != on {
        if let Err(e) = site::preflight_delete(cfg).map_err(|_| {
            Error::new("MySQL is not running; WordPress's address is in its database.")
                .hint("wsv stack start mysql")
        }) {
            return fail(out, &e);
        }
        match root_password(cfg, out, args.db_root_password.as_deref(), &reporter) {
            Ok(Ok(p)) => Some(p),
            Ok(Err(Cancelled)) => return cancelled(out),
            Err(e) => return fail(out, &e),
        }
    } else {
        None
    };
    if on && !plan.https && out.human() && certs_untrusted(cfg) {
        eprintln!(
            "{DIM}HTTPS: wsv adds its local certificate authority to {}; {}{DIM:#}",
            wsv_core::platform::TRUST_STORE,
            trust_prompt_note()
        );
    }
    match site::set_https(cfg, &plan, on, password.as_deref(), &reporter) {
        Ok(report) => {
            #[derive(Serialize)]
            struct Report<'a> {
                ok: bool,
                site: &'a HttpsReport,
                warnings: Vec<String>,
                elapsed_ms: u128,
            }
            out.print_json(&Report {
                ok: true,
                site: &report,
                warnings: reporter.take_warnings(),
                elapsed_ms: t0.elapsed().as_millis(),
            });
            if out.human() {
                let state = if on { "on" } else { "off" };
                if report.unchanged {
                    println!(
                        "{DIM}•{DIM:#} HTTPS is already {state} for {BOLD}{}{BOLD:#}: {}",
                        report.name, report.url
                    );
                } else {
                    println!(
                        "{GREEN}✓{GREEN:#} HTTPS {state} for {BOLD}{}{BOLD:#} {DIM}({:.1}s){DIM:#}",
                        report.name,
                        t0.elapsed().as_secs_f64()
                    );
                    println!("  {DIM}{:<9}{DIM:#} {}", "URL", report.url);
                    if let Some(c) = &report.certificate {
                        println!("  {DIM}{:<9}{DIM:#} {}", "Cert", c.display());
                    }
                    if let Some(n) = report.replaced {
                        println!(
                            "  {GREEN}✓{GREEN:#} Address changed in {n} database value(s): settings, links in posts, serialized options."
                        );
                    }
                    if let Some(ca) = &report.ca {
                        print_ca(ca);
                    }
                }
            }
            ExitCode::SUCCESS
        }
        Err(e) => fail(out, &e),
    }
}

// ---------------------------------------------------------------------------
// php <version>|default

fn php(cfg: &Config, out: Out, args: SitePhpArgs) -> ExitCode {
    let reporter = CliReporter::new(out);
    let name = match site_name(out, args.name.clone(), false) {
        Ok(Some(n)) => n,
        Ok(None) => return cancelled(out),
        Err(e) => return fail(out, &e),
    };
    let plan = match site::php_plan(cfg, &name) {
        Ok(p) => p,
        Err(e) => return fail(out, &e),
    };
    let wanted = match args.version.as_deref() {
        Some(v) if v.eq_ignore_ascii_case("default") => None,
        Some(v) => match php_pool::parse_minor(v) {
            Ok(m) => Some(m),
            Err(e) => return fail(out, &e),
        },
        None if prompt::interactive(out) => {
            let now = php_label(plan.php, plan.php_version.as_deref());
            match ask_php(
                &plan.choices,
                plan.php,
                &format!("PHP version for {} (now {now})", plan.name),
            ) {
                Ok(p) => p,
                Err(Cancelled) => return cancelled(out),
            }
        }
        None => {
            return fail(
                out,
                &prompt::not_interactive(
                    "Say which PHP version the site runs on",
                    &format!("wsv site php {name} 8.3 (or default)"),
                ),
            );
        }
    };
    let t0 = Instant::now();
    match site::set_php(cfg, &plan, wanted, &reporter) {
        Ok(report) => {
            #[derive(Serialize)]
            struct Report<'a> {
                ok: bool,
                site: &'a PhpReport,
                warnings: Vec<String>,
                elapsed_ms: u128,
            }
            out.print_json(&Report {
                ok: true,
                site: &report,
                warnings: reporter.take_warnings(),
                elapsed_ms: t0.elapsed().as_millis(),
            });
            if out.human() {
                let label = php_label(report.php, report.php_version.as_deref());
                if report.unchanged {
                    println!(
                        "{DIM}•{DIM:#} {BOLD}{}{BOLD:#} already runs on PHP {label}",
                        report.name
                    );
                } else {
                    println!(
                        "{GREEN}✓{GREEN:#} {BOLD}{}{BOLD:#} runs on PHP {label} {DIM}({:.1}s){DIM:#}",
                        report.name,
                        t0.elapsed().as_secs_f64()
                    );
                    for line in &report.php_pools {
                        println!("  {GREEN}✓{GREEN:#} {line}");
                    }
                    if let Some(n) = &report.nginx {
                        let mark = if n.ok {
                            format!("{GREEN}✓{GREEN:#}")
                        } else {
                            format!("{YELLOW}!{YELLOW:#}")
                        };
                        println!("  {mark} {}", n.message.lines().next().unwrap_or_default());
                    }
                }
            }
            ExitCode::SUCCESS
        }
        Err(e) => fail(out, &e),
    }
}

// ---------------------------------------------------------------------------
// delete

fn print_plan(p: &DeletePlan) {
    eprintln!(
        "{YELLOW}!{YELLOW:#} This will delete site {BOLD}{}{BOLD:#}:",
        p.name
    );
    let row = |k: &str, v: String| eprintln!("  {DIM}{k:<9}{DIM:#} {v}");
    row(
        "Path",
        format!(
            "{}{}",
            p.path.display(),
            match (p.has_directory, p.keep_folder) {
                (false, _) => " (not found)",
                (true, true) => " (its contents; the folder itself is kept: it existed before)",
                (true, false) => "",
            }
        ),
    );
    row("Database", p.db_name.clone());
    row("DB user", p.db_user.clone());
    row(
        "Nginx",
        format!(
            "{}{}",
            p.nginx_config,
            if p.has_nginx_config {
                ""
            } else {
                " (not found)"
            }
        ),
    );
    row("Hosts", hosts::entry(&p.host));
    if !p.has_directory {
        eprintln!(
            "  {DIM}The folder is gone; any database, user, Nginx config and hosts entry left are removed.{DIM:#}"
        );
    }
}

fn delete(cfg: &Config, out: Out, args: SiteDeleteArgs) -> ExitCode {
    let reporter = CliReporter::new(out);
    let name = match site_name(out, args.name.clone(), false) {
        Ok(Some(n)) => n,
        Ok(None) => return cancelled(out),
        Err(e) => return fail(out, &e),
    };
    let plan = match site::delete_plan(cfg, &name) {
        Ok(p) => p,
        Err(e) => return fail(out, &e),
    };
    if out.human() {
        print_plan(&plan);
    }
    if !args.yes {
        if !prompt::interactive(out) {
            return fail(
                out,
                &prompt::not_interactive(
                    "Deleting a site needs confirmation",
                    &format!("Confirm with -y: wsv site delete {name} -y"),
                ),
            );
        }
        match prompt::confirm("Delete this site?", false) {
            Ok(true) => {}
            _ => return cancelled(out),
        }
    }
    // Pre-flight: MySQL must be reachable, or nothing is deleted.
    if let Err(e) = site::preflight_delete(cfg) {
        return fail(out, &e);
    }
    let t0 = Instant::now();
    let password = match root_password(cfg, out, args.db_root_password.as_deref(), &reporter) {
        Ok(Ok(p)) => p,
        Ok(Err(Cancelled)) => return cancelled(out),
        Err(e) => return fail(out, &e),
    };
    let hosts = match hosts_mode(
        cfg,
        out,
        &plan.host,
        Action::Remove,
        args.skip_hosts,
        args.yes,
    ) {
        Ok(h) => h,
        Err(Cancelled) => return cancelled(out),
    };
    match site::delete(cfg, &plan, &password, hosts, &reporter) {
        Ok(report) => {
            #[derive(Serialize)]
            struct Report<'a> {
                ok: bool,
                site: &'a DeleteReport,
                warnings: Vec<String>,
                elapsed_ms: u128,
            }
            out.print_json(&Report {
                ok: true,
                site: &report,
                warnings: reporter.take_warnings(),
                elapsed_ms: t0.elapsed().as_millis(),
            });
            if out.human() {
                println!(
                    "{GREEN}✓{GREEN:#} Site {BOLD}{}{BOLD:#} deleted {DIM}({:.1}s){DIM:#}",
                    report.name,
                    t0.elapsed().as_secs_f64()
                );
                println!("  {DIM}{}{DIM:#}", report.hosts.message);
                if !report.directory.ok {
                    println!("  {YELLOW}!{YELLOW:#} {}", report.directory.message);
                } else if plan.keep_folder {
                    println!("  {DIM}{}{DIM:#}", report.directory.message);
                }
            }
            ExitCode::SUCCESS
        }
        Err(e) => fail(out, &e),
    }
}
