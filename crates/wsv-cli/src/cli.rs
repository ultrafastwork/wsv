//! Command-line definition (clap derive).

use clap::builder::{PossibleValuesParser, TypedValueParser};
use clap::{Args, Parser, Subcommand, ValueEnum};
use wsv_core::ServiceKind;

const AFTER_HELP: &str = "\
Environment:
  NGINX_PATH, PHP_PATH, MYSQL_PATH,  Install folders (default C:/tools/<stack>)
  REDIS_PATH, VALKEY_PATH,
  MAILPIT_PATH
  NGINX_CONFIG_PATH, ...             Config folders (default C:/ProgramData/<stack>)
  PHP_WORKERS                        PHP FastCGI workers, 1-32 (default 4)
  DOCUMENT_ROOT                      Site folders (default C:/www; wsv config document-root)
  WSV_MYSQL_ROOT_PASSWORD            MySQL root password (safer than a flag)
  WSV_WP_ADMIN_PASSWORD              WordPress admin password for site create
  WSV_HOSTS_FILE                     Hosts file to edit (default: the system one)
  WSV_DATA_DIR                       wsv's own files and logs (default %LOCALAPPDATA%/wsv)
  WSV_ENV_FILE                       .env file to read (default <WSV_DATA_DIR>/.env)
  NO_COLOR                           Disable colors

Services: nginx, php, mysql, and the optional redis, valkey and mailpit.
Without a service name, status/start/stop cover nginx, php, mysql and any
installed optional service. Valkey and Redis share port 6379: with both
installed, start (all) starts Valkey only.

Run `wsv` without arguments in a terminal for an interactive menu.";

#[derive(Debug, Parser)]
#[command(
    name = "wsv",
    version,
    about = "Manage a local web stack: Nginx, PHP (FastCGI), MySQL, Redis or Valkey, and Mailpit",
    after_help = AFTER_HELP,
)]
pub struct Cli {
    #[command(flatten)]
    pub global: GlobalArgs,
    /// No command: the interactive menu (in a terminal), else this help.
    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Debug, Args)]
pub struct GlobalArgs {
    /// Print JSON (stable schema, for scripts and the GUI)
    #[arg(long, global = true)]
    pub json: bool,
    /// Show more detail
    #[arg(short, long, global = true, conflicts_with = "quiet")]
    pub verbose: bool,
    /// Print nothing except errors; rely on the exit code
    #[arg(short, long, global = true)]
    pub quiet: bool,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Control and install the services: status, start, stop, restart, install, list, use
    #[command(subcommand)]
    Stack(StackCommand),
    /// Manage sites: list, info, create (WordPress), delete, https
    #[command(subcommand)]
    Site(SiteCommand),
    /// Settings: the MySQL root password, the local CA of HTTPS sites
    #[command(subcommand)]
    Config(ConfigCommand),
    /// The supervisor (wsvd): keeps started services running, restarting the ones that stop
    #[command(subcommand)]
    Supervisor(SupervisorCommand),
    /// Update wsv itself to the newest signed release: shows what changed, then asks
    SelfUpdate(SelfUpdateArgs),
    /// Remove wsv itself: its folder, PATH entry and Start Menu shortcut (sites, databases and stacks stay)
    Uninstall(UninstallArgs),
    /// Print a shell completion script, e.g. `wsv completions pwsh | Out-String | Invoke-Expression`
    Completions {
        #[arg(value_enum)]
        shell: CompletionShell,
    },
    // The internal `php-watchdog`, `hosts-helper` and `wsvd` commands are
    // handled before clap, by `wsv_core::internal::dispatch` (shared with
    // wsv-gui).
}

#[derive(Debug, Args)]
pub struct SelfUpdateArgs {
    /// Only say whether there is a newer version, and what changed
    #[arg(long, conflicts_with = "yes")]
    pub check: bool,
    /// Install without asking
    #[arg(short, long)]
    pub yes: bool,
}

#[derive(Debug, Args)]
pub struct UninstallArgs {
    /// Also delete wsv's data folder: settings, logs, and the list of your sites (not the sites)
    #[arg(long)]
    pub remove_data: bool,
    /// Also delete the stored MySQL root password (MySQL keeps it)
    #[arg(long)]
    pub remove_mysql_password: bool,
    /// Also remove the local certificate authority (browsers then warn about HTTPS sites)
    #[arg(long)]
    pub remove_ca: bool,
    /// Also remove the hosts entries of wsv's sites (their addresses then stop working)
    #[arg(long)]
    pub remove_hosts: bool,
    /// Show what would be removed, and change nothing
    #[arg(long)]
    pub dry_run: bool,
    /// Don't ask; elevate (UAC) for the hosts file if needed
    #[arg(short, long)]
    pub yes: bool,
}

#[derive(Debug, Subcommand)]
pub enum SupervisorCommand {
    /// Show whether wsvd runs, what it keeps running and what it did lately. Exit code 3 if it isn't running.
    Status,
    /// Start wsvd: it keeps the services that run now running
    Start,
    /// Stop wsvd (the services keep running)
    Stop,
    /// Stop and start wsvd, e.g. after upgrading wsv (it runs from a copy)
    Restart,
    /// Start wsvd with `wsv stack start` and when wsv-gui opens, and start it now
    Enable,
    /// No longer start wsvd by itself, and stop it
    Disable,
    /// Show the settings, or change them
    Config {
        /// Start wsvd with `wsv stack start` and when wsv-gui opens
        #[arg(long, value_name = "on|off", value_parser = ["on", "off"])]
        auto_start: Option<String>,
        /// Restart services that stop unexpectedly (off: only report it)
        #[arg(long, value_name = "on|off", value_parser = ["on", "off"])]
        restart_crashed: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum SiteCommand {
    /// List the sites wsv made
    List,
    /// Show a site's paths, database, Nginx config and WordPress version
    Info {
        /// Site name (asked for if omitted)
        name: Option<String>,
    },
    /// Create a WordPress site (new, or from a folder or backup): database, WordPress, Nginx, hosts
    // Boxed: by far the largest set of arguments.
    Create(Box<SiteCreateArgs>),
    /// Delete a site: database and user, Nginx config, hosts entry, files
    Delete(SiteDeleteArgs),
    /// Serve a site over HTTPS (on) or plain HTTP (off): certificate, Nginx, address in WordPress
    Https(SiteHttpsArgs),
    /// Pin a site to an installed PHP version (default: follow the active version)
    Php(SitePhpArgs),
    /// List the WordPress releases site create can install (newest of each branch)
    WpVersions,
}

#[derive(Debug, Args)]
pub struct SitePhpArgs {
    /// Site name (asked for if omitted)
    pub name: Option<String>,
    /// A PHP version installed here, e.g. 8.3 (its newest release runs the
    /// site), or "default" to follow the active version. Shows the current
    /// one if omitted without a terminal
    #[arg(value_name = "VERSION")]
    pub version: Option<String>,
}

#[derive(Debug, Args)]
pub struct SiteHttpsArgs {
    /// Site name (asked for if omitted)
    pub name: Option<String>,
    /// on: HTTPS with a certificate from the local CA (http:// redirects); off: plain HTTP
    #[arg(value_parser = ["on", "off"])]
    pub state: Option<String>,
    /// MySQL root password, for a WordPress site's address (prefer
    /// WSV_MYSQL_ROOT_PASSWORD or the stored one)
    #[arg(long, value_name = "PASSWORD")]
    pub db_root_password: Option<String>,
}

#[derive(Debug, Args)]
pub struct SiteCreateArgs {
    /// Site name: any text ("My site" becomes my-site, at my-site.local)
    pub name: Option<String>,
    /// MySQL root password (prefer WSV_MYSQL_ROOT_PASSWORD or the stored one)
    #[arg(long, value_name = "PASSWORD")]
    pub db_root_password: Option<String>,
    /// Start from an existing WordPress folder (copied), a backup archive
    /// (zip, .tar.gz, .tar.xz) with a .sql dump, or an All-in-One WP
    /// Migration backup (.wpress): files, database, and the old address
    /// replaced by the new one
    #[arg(long, value_name = "FOLDER|ARCHIVE", conflicts_with_all = ["wp_version", "title", "admin_user", "admin_password", "admin_email", "skip_install"])]
    pub from: Option<std::path::PathBuf>,
    /// The dump to import with --from (.sql or .sql.gz; default: the one in
    /// the folder or backup)
    #[arg(long, value_name = "FILE", requires = "from")]
    pub sql: Option<std::path::PathBuf>,
    /// WordPress release: latest (default), a branch (7.0 = newest 7.0.x) or
    /// an exact one (7.0.9); a chosen one keeps core auto-updates off
    #[arg(long, value_name = "VERSION")]
    pub wp_version: Option<String>,
    /// What PHP may open: all files (default), or only the site's folder
    /// and the temp folder (open_basedir)
    #[arg(long, value_name = "ACCESS", value_parser = ["all", "site"])]
    pub file_access: Option<String>,
    /// The site's folder: a new or empty one, anywhere (default: <document
    /// root>/<name>). An existing folder is emptied, not removed, on delete
    #[arg(long, value_name = "DIR")]
    pub path: Option<std::path::PathBuf>,
    /// The host name to serve it at (default: <name>.local), e.g. shop.test
    #[arg(long, value_name = "HOST")]
    pub domain: Option<String>,
    /// Serve it over HTTPS with a certificate from wsv's local CA (made and
    /// trusted on first use). http:// redirects to it
    #[arg(long)]
    pub https: bool,
    /// Run it on this installed PHP version, e.g. 8.3 (its newest release;
    /// default: the active version). Install more with: wsv stack install
    /// php --version 8.3 --no-activate
    #[arg(long, value_name = "VERSION")]
    pub php: Option<String>,
    /// Site title for the installer (default: the site name as typed)
    #[arg(long)]
    pub title: Option<String>,
    /// WordPress admin user (default: admin)
    #[arg(long, value_name = "USER")]
    pub admin_user: Option<String>,
    /// WordPress admin password (prefer WSV_WP_ADMIN_PASSWORD; generated if none)
    #[arg(long, value_name = "PASSWORD")]
    pub admin_password: Option<String>,
    /// WordPress admin email (default with -y: admin@localhost.local)
    #[arg(long, value_name = "EMAIL")]
    pub admin_email: Option<String>,
    /// Don't run the WordPress installer (finish it in the browser)
    #[arg(long)]
    pub skip_install: bool,
    /// Don't touch the hosts file
    #[arg(long)]
    pub skip_hosts: bool,
    /// Don't ask: use defaults, and elevate (UAC) for the hosts file if needed
    #[arg(short, long)]
    pub yes: bool,
}

#[derive(Debug, Args)]
pub struct SiteDeleteArgs {
    /// Site name (asked for if omitted)
    pub name: Option<String>,
    /// MySQL root password (prefer WSV_MYSQL_ROOT_PASSWORD or the stored one)
    #[arg(long, value_name = "PASSWORD")]
    pub db_root_password: Option<String>,
    /// Don't touch the hosts file
    #[arg(long)]
    pub skip_hosts: bool,
    /// Don't ask for confirmation; elevate (UAC) for the hosts file if needed
    #[arg(short, long)]
    pub yes: bool,
}

#[derive(Debug, Subcommand)]
pub enum ConfigCommand {
    /// Set the MySQL root password (applied to MySQL if needed) and store it in the OS keyring
    MysqlPassword {
        /// Delete the stored password instead
        #[arg(short, long)]
        delete: bool,
        /// Read the new password from the first line of stdin (for scripts)
        #[arg(long, conflicts_with = "delete")]
        password_stdin: bool,
        /// Don't ask for confirmation
        #[arg(short, long)]
        yes: bool,
    },
    /// Show or change the document root, the folder new sites go in (saved in wsv's .env)
    DocumentRoot {
        /// The new folder (made if missing); sites already made stay where they are
        #[arg(conflicts_with = "reset")]
        path: Option<std::path::PathBuf>,
        /// Go back to the default folder
        #[arg(long)]
        reset: bool,
    },
    /// Show the local certificate authority of HTTPS sites; add it to or remove it from the trust store
    Ca {
        /// Make it if needed and trust it (Windows may ask; macOS wants the password; Linux uses sudo)
        #[arg(long, conflicts_with = "untrust")]
        trust: bool,
        /// Remove it from the trust store (browsers then warn about HTTPS sites)
        #[arg(long)]
        untrust: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum StackCommand {
    /// Show whether services are running (all if omitted). Exit code 3 if any isn't.
    Status {
        #[arg(value_parser = service_parser())]
        service: Option<ServiceKind>,
    },
    /// Start services (all if omitted: mysql, installed valkey or redis/mailpit, php, nginx)
    Start {
        #[arg(value_parser = service_parser())]
        service: Option<ServiceKind>,
    },
    /// Stop services (all if omitted: nginx, php, installed mailpit/valkey/redis, mysql)
    Stop {
        #[arg(value_parser = service_parser())]
        service: Option<ServiceKind>,
    },
    /// Restart one service (Nginx: the config is checked first)
    Restart {
        #[arg(value_parser = service_parser())]
        service: ServiceKind,
    },
    /// Download (HTTPS, SHA-256 checked) and activate a catalog release (nginx, php, mysql if omitted)
    Install {
        #[arg(value_parser = service_parser())]
        stack: Option<ServiceKind>,
        /// Release to install: exact (8.4.28) or a prefix (8.4 = newest 8.4.x)
        #[arg(long, value_name = "VERSION", requires = "stack")]
        version: Option<String>,
        /// Reinstall or upgrade even if a version is active, and download again
        #[arg(short, long)]
        force: bool,
        /// Use the copy your package manager installed (Linux; automatic for
        /// stacks the catalog has no build of, e.g. Nginx and Redis)
        #[arg(long, requires = "stack")]
        system: bool,
        /// Only download it: the active version stays (PHP: sites can then
        /// be pinned to it with `wsv site php`)
        #[arg(long, requires = "stack")]
        no_activate: bool,
        /// Don't ask before a MySQL upgrade that can't be undone (8.4 to 9.7)
        #[arg(short, long)]
        yes: bool,
    },
    /// Show installed and available versions (* = active)
    List {
        #[arg(value_parser = service_parser())]
        stack: Option<ServiceKind>,
    },
    /// Check for newer releases: in this wsv's catalog (installable now)
    /// and upstream (they arrive with a wsv update)
    Outdated {
        /// One stack (installed ones if omitted)
        #[arg(value_parser = service_parser())]
        stack: Option<ServiceKind>,
    },
    /// Activate an installed version (the catalog default if omitted)
    Use {
        #[arg(value_parser = service_parser())]
        stack: ServiceKind,
        /// Exact (8.4.28) or a prefix (8.4 = newest installed 8.4.x)
        version: Option<String>,
        /// Don't ask before a MySQL upgrade that can't be undone (8.4 to 9.7)
        #[arg(short, long)]
        yes: bool,
    },
}

fn service_parser() -> impl TypedValueParser<Value = ServiceKind> {
    PossibleValuesParser::new(ServiceKind::ALL.map(ServiceKind::id))
        .map(|s| s.parse::<ServiceKind>().expect("listed above"))
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CompletionShell {
    #[value(alias = "powershell")]
    Pwsh,
    Bash,
    Zsh,
    Fish,
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn cli_is_valid() {
        Cli::command().debug_assert();
    }

    #[test]
    fn parses_services() {
        let cli = Cli::try_parse_from(["wsv", "stack", "restart", "php", "--json"]).unwrap();
        assert!(cli.global.json);
        assert!(matches!(
            cli.command,
            Some(Command::Stack(StackCommand::Restart {
                service: ServiceKind::Php
            }))
        ));
        assert!(Cli::try_parse_from(["wsv"]).unwrap().command.is_none());
        assert!(Cli::try_parse_from(["wsv", "stack", "restart"]).is_err());
        assert!(Cli::try_parse_from(["wsv", "stack", "start", "apache"]).is_err());
        for id in ["redis", "valkey", "mailpit"] {
            let cli = Cli::try_parse_from(["wsv", "stack", "start", id]).unwrap();
            assert!(matches!(
                cli.command,
                Some(Command::Stack(StackCommand::Start { service: Some(k) })) if k.id() == id
            ));
        }
        assert!(Cli::try_parse_from(["wsv", "-q", "-v", "stack", "status"]).is_err());
    }

    #[test]
    fn parses_install_and_use() {
        let cli = Cli::try_parse_from(["wsv", "stack", "install", "php", "--version", "8.4", "-f"])
            .unwrap();
        assert!(matches!(
            cli.command,
            Some(Command::Stack(StackCommand::Install {
                stack: Some(ServiceKind::Php),
                version: Some(ref v),
                force: true,
                system: false,
                no_activate: false,
                yes: false,
            })) if v == "8.4"
        ));
        let cli = Cli::try_parse_from([
            "wsv",
            "stack",
            "install",
            "php",
            "--version",
            "8.3",
            "--no-activate",
        ])
        .unwrap();
        assert!(matches!(
            cli.command,
            Some(Command::Stack(StackCommand::Install {
                no_activate: true,
                ..
            }))
        ));
        assert!(Cli::try_parse_from(["wsv", "stack", "install", "--no-activate"]).is_err());
        let cli = Cli::try_parse_from(["wsv", "site", "php", "blog", "8.3"]).unwrap();
        assert!(matches!(
            cli.command,
            Some(Command::Site(SiteCommand::Php(SitePhpArgs { name: Some(ref n), version: Some(ref v) })))
                if n == "blog" && v == "8.3"
        ));
        let cli = Cli::try_parse_from(["wsv", "stack", "install", "nginx", "--system"]).unwrap();
        assert!(matches!(
            cli.command,
            Some(Command::Stack(StackCommand::Install { system: true, .. }))
        ));
        // --version and --system need a stack
        assert!(Cli::try_parse_from(["wsv", "stack", "install", "--version", "8.4"]).is_err());
        assert!(Cli::try_parse_from(["wsv", "stack", "install", "--system"]).is_err());
        assert!(Cli::try_parse_from(["wsv", "stack", "use"]).is_err());
        let cli = Cli::try_parse_from(["wsv", "stack", "use", "php", "8.5"]).unwrap();
        assert!(matches!(
            cli.command,
            Some(Command::Stack(StackCommand::Use { stack: ServiceKind::Php, version: Some(ref v), yes: false })) if v == "8.5"
        ));
    }

    #[test]
    fn parses_site_and_config() {
        let cli = Cli::try_parse_from([
            "wsv",
            "site",
            "create",
            "blog",
            "--skip-hosts",
            "-y",
            "--admin-email",
            "a@b",
        ])
        .unwrap();
        let Some(Command::Site(SiteCommand::Create(a))) = cli.command else {
            panic!("not site create");
        };
        assert_eq!(a.name.as_deref(), Some("blog"));
        assert!(a.skip_hosts && a.yes && !a.skip_install);
        assert_eq!(a.admin_email.as_deref(), Some("a@b"));
        assert_eq!(a.wp_version, None);
        assert_eq!(a.file_access, None);

        let cli = Cli::try_parse_from([
            "wsv",
            "site",
            "create",
            "My site",
            "--wp-version",
            "7.0",
            "--file-access",
            "site",
        ])
        .unwrap();
        let Some(Command::Site(SiteCommand::Create(a))) = cli.command else {
            panic!("not site create");
        };
        assert_eq!(a.name.as_deref(), Some("My site"));
        assert_eq!(a.wp_version.as_deref(), Some("7.0"));
        assert_eq!(a.file_access.as_deref(), Some("site"));
        assert!(
            Cli::try_parse_from(["wsv", "site", "create", "x", "--file-access", "none"]).is_err()
        );
        assert!(matches!(
            Cli::try_parse_from(["wsv", "site", "wp-versions"])
                .unwrap()
                .command,
            Some(Command::Site(SiteCommand::WpVersions))
        ));

        let cli = Cli::try_parse_from(["wsv", "site", "delete", "blog", "-y", "--json"]).unwrap();
        assert!(matches!(
            cli.command,
            Some(Command::Site(SiteCommand::Delete(SiteDeleteArgs {
                yes: true,
                ..
            })))
        ));
        assert!(Cli::try_parse_from(["wsv", "site", "list", "extra"]).is_err());
        assert!(
            Cli::try_parse_from(["wsv", "config", "mysql-password", "-d", "--password-stdin"])
                .is_err()
        );
        assert!(Cli::try_parse_from(["wsv", "config", "mysql-password", "--delete", "-y"]).is_ok());
        assert!(Cli::try_parse_from(["wsv", "config", "document-root"]).is_ok());
        assert!(Cli::try_parse_from(["wsv", "config", "document-root", "D:/sites"]).is_ok());
        assert!(Cli::try_parse_from(["wsv", "config", "document-root", "--reset"]).is_ok());
        assert!(
            Cli::try_parse_from(["wsv", "config", "document-root", "D:/sites", "--reset"]).is_err()
        );
    }

    #[test]
    fn parses_https() {
        let cli = Cli::try_parse_from(["wsv", "site", "create", "blog", "--https", "-y"]).unwrap();
        let Some(Command::Site(SiteCommand::Create(a))) = cli.command else {
            panic!("not site create");
        };
        assert!(a.https);
        let cli = Cli::try_parse_from(["wsv", "site", "https", "blog", "off"]).unwrap();
        assert!(matches!(
            cli.command,
            Some(Command::Site(SiteCommand::Https(SiteHttpsArgs { name: Some(ref n), state: Some(ref s), .. }))) if n == "blog" && s == "off"
        ));
        assert!(Cli::try_parse_from(["wsv", "site", "https", "blog", "maybe"]).is_err());
        assert!(matches!(
            Cli::try_parse_from(["wsv", "config", "ca", "--trust"])
                .unwrap()
                .command,
            Some(Command::Config(ConfigCommand::Ca {
                trust: true,
                untrust: false
            }))
        ));
        assert!(Cli::try_parse_from(["wsv", "config", "ca", "--trust", "--untrust"]).is_err());
    }

    #[test]
    fn parses_self_update() {
        let cli = Cli::try_parse_from(["wsv", "self-update", "--check"]).unwrap();
        assert!(matches!(
            cli.command,
            Some(Command::SelfUpdate(SelfUpdateArgs {
                check: true,
                yes: false
            }))
        ));
        assert!(Cli::try_parse_from(["wsv", "self-update", "--check", "--yes"]).is_err());
    }

    #[test]
    fn parses_uninstall() {
        let cli = Cli::try_parse_from(["wsv", "uninstall", "--yes", "--remove-ca"]).unwrap();
        let Some(Command::Uninstall(a)) = cli.command else {
            panic!("not uninstall");
        };
        assert!(a.yes && a.remove_ca);
        assert!(!a.remove_data && !a.remove_mysql_password && !a.remove_hosts && !a.dry_run);
    }

    #[test]
    fn parses_supervisor() {
        for (args, ok) in [
            (&["wsv", "supervisor", "status", "--json"][..], true),
            (&["wsv", "supervisor", "enable"], true),
            (
                &["wsv", "supervisor", "config", "--restart-crashed", "off"],
                true,
            ),
            (
                &["wsv", "supervisor", "config", "--auto-start", "maybe"],
                false,
            ),
            (&["wsv", "supervisor"], false),
        ] {
            assert_eq!(Cli::try_parse_from(args).is_ok(), ok, "{args:?}");
        }
        let cli =
            Cli::try_parse_from(["wsv", "supervisor", "config", "--auto-start", "on"]).unwrap();
        assert!(matches!(
            cli.command,
            Some(Command::Supervisor(SupervisorCommand::Config { auto_start: Some(ref a), restart_crashed: None })) if a == "on"
        ));
    }
}
