# WSV - Web Server Manager for Windows 11

<p align="center"><img src="assets/wsv-logo.png" alt="wsv" width="240"></p>

Manage a local web stack (Nginx, PHP FastCGI, MySQL, and optionally Redis or Valkey, and Mailpit) on Windows 11 from a fast CLI (`wsv`) and a native desktop app (`wsv-gui`). Both are written in Rust and share one core.

Website: <https://wsv.ultrafast.work>

## Requirements

- Windows 11
- The stacks live under `C:/tools/{nginx,php,mysql,redis,valkey,mailpit}`; `wsv stack install` downloads them
- To build from source: Rust (stable, installed with [rustup](https://rustup.rs); `rust-toolchain.toml` pins the channel and components) and the MSVC toolchain with the Windows SDK (rustup's default on Windows; its `rc.exe` embeds the app icon)

## Installation

Install the latest release (no admin rights needed) from PowerShell 7:

```pwsh
irm https://raw.githubusercontent.com/ultrafastwork/wsv/main/scripts/install.ps1 | iex
```

It downloads `wsv-<version>-windows-x86_64.zip` from the [releases](https://github.com/ultrafastwork/wsv/releases), checks its SHA-256 against the release's `latest.json`, and unpacks `wsv.exe` and `wsv-gui.exe` into `%LOCALAPPDATA%\Programs\wsv`. It also adds that folder to your `PATH` (new terminals) and adds a **wsv** Start Menu shortcut and an entry in Windows' **Settings > Apps > Installed apps**. Run it again to repair an install. Both executables carry the wsv icon ([assets/wsv.ico](assets/wsv.ico)).

### Updates

The desktop app checks for a newer wsv when it starts, then again every hour while its window is open and every six hours while it sits in the tray. A failed background check (offline) stays quiet. **Settings › Updates** shows the result and has **Check now**. When there is a newer version, the sidebar shows **Update & restart**, and the tray menu gets **Update to vX…** and a line in its tooltip. If the window is closed, a Windows notification says so too, once per version; clicking it opens Settings. **Skip this version** in Settings silences the sidebar, the tray and the notification for that one version; **Check now** still shows it, with **Don't skip** to undo, and the next newer version is announced as usual. A newer version is downloaded in the background, so installing it doesn't wait for the download (switch **Download updates in the background** in Settings, on by default; a skipped version isn't downloaded, and a failed download stays quiet and is tried again at the next check). Nothing installs by itself. **Install … and restart** does the following:

- downloads the release unless that was done already, and checks it right before installing: the manifest (`latest.json`) must carry a valid Ed25519 signature from wsv's release key, whose public half is built into wsv ([assets/release-key.pub](assets/release-key.pub)), and the zip must match the SHA-256 in that signed manifest;
- replaces `wsv.exe` and `wsv-gui.exe` in the install folder, then restarts the app.

It never installs an older version. Services keep running during an update. A running `wsv.exe` (the PHP watchdog, wsvd) keeps its old copy until it restarts. The app restarts an outdated wsvd at launch, and the next PHP restart picks up the new watchdog.

Without the app, the CLI does the same, with the same checks:

```pwsh
wsv self-update            # shows the newer version and what changed, asks, installs
wsv self-update --check    # only looks (--json for scripts)
wsv self-update --yes      # doesn't ask
```

If the app is open or wsvd runs, it tells you to restart them: they keep the old version until then. Only a copy installed from a release updates itself, never one from `cargo install`.

A release also brings the newest stack versions, because the catalog of versions and checksums is built into wsv. See [Keeping the stacks current](#keeping-the-stacks-current).

### Uninstall

```pwsh
wsv uninstall             # shows what goes and what stays, then asks (--dry-run only shows it)
```

Or press **Uninstall** in Windows' **Settings > Apps > Installed apps**. If wsv no longer runs, this script does the same without it:

```pwsh
irm https://raw.githubusercontent.com/ultrafastwork/wsv/main/scripts/uninstall.ps1 | iex
```

It closes the app, stops `wsvd` and PHP (which runs under wsv's watchdog), and deletes `%LOCALAPPDATA%\Programs\wsv`, its `PATH` entry, its Start Menu shortcut and its entry in the installed apps. Only a folder holding wsv's `.wsv-app` file is deleted. Other running services keep running; `wsv stack stop` stops them first.

Your sites, their databases, the stacks in `C:/tools` and their configuration in `C:/ProgramData` always stay. wsv's own leftovers stay too, unless you tick them or name them:

| Option | Also removes |
|---|---|
| `--remove-data` | wsv's data folder `%LOCALAPPDATA%\wsv`: settings, logs and the list of your sites (not the sites) |
| `--remove-mysql-password` | The MySQL root password in Windows Credential Manager (MySQL keeps it, so note it down) |
| `--remove-ca` | The local certificate authority; browsers then warn about your HTTPS sites |
| `--remove-hosts` | The hosts entries of your sites (asks for administrator rights) |

`--yes` skips the question. The script has the same options: `-RemoveData`, `-RemoveMysqlPassword`, `-RemoveCa`, `-RemoveHosts`, `-Yes`, `-DryRun`.

### From source

```pwsh
git clone https://github.com/ultrafastwork/wsv C:\tools\wsv
cd C:\tools\wsv
cargo install --path crates/wsv-cli --locked   # the `wsv` command
cargo install --path crates/wsv-gui --locked   # the `wsv-gui` desktop app
```

If your Rust builds go to another folder (e.g. `build.target-dir = "D:/cargo-target"` in `%USERPROFILE%\.cargo\config.toml`, to keep a small C: drive free), pass that folder to `cargo install` too. `cargo install` ignores the setting, so without `--target-dir` it would build everything again in a temp folder on C:.

These binaries go to `%USERPROFILE%\.cargo\bin`. They don't update themselves, because that folder holds other programs too. To update them, `git pull` and run the same commands again.
Shell completions:

```pwsh
wsv completions pwsh | Out-String | Invoke-Expression   # add to your $PROFILE
```

## Usage

```pwsh
wsv                              # interactive menu (in a terminal)
wsv --help                       # help; every subcommand has --help too
wsv --version                    # or -V
wsv self-update [--check]        # update wsv itself

# Services: nginx, php, mysql, redis, valkey, mailpit. Without a name: nginx,
# php, mysql, plus redis/valkey/mailpit once installed (Redis and Valkey share
# port 6379: with both installed, start without a name starts Valkey only).
wsv stack status [service]             # exit code 3 if any requested service is down
wsv stack start  [service]             # order: mysql, redis, valkey, mailpit, php, nginx
wsv stack stop   [service]             # order: nginx, php, mailpit, valkey, redis, mysql
wsv stack restart <service>            # Nginx: the config is checked first

# Install and switch versions
wsv stack install                      # nginx, php, mysql, at the catalog's default version
wsv stack install valkey               # optional stacks are installed by name (redis, valkey, mailpit)
wsv stack install php --version 8.4    # newest 8.4.x in the catalog
wsv stack install nginx --force        # download again / upgrade to the default
wsv stack install php --version 8.3 --no-activate   # add PHP 8.3 for pinned sites; the active one stays
wsv stack list [stack]                 # installed and available versions, * = active
wsv stack use php 8.4                  # newest installed 8.4.x (or exact: 8.4.28)
wsv stack use php                      # back to the catalog default
wsv stack install mysql --version 9.7  # the newer MySQL LTS line (asks first: there is no way back in place)
wsv stack outdated [stack]             # newer releases: in the catalog (installable) and upstream

# Sites
wsv site list
wsv site info blog [-v]
wsv site create blog                   # asks what it needs, then DB, WordPress, Nginx, hosts
wsv site create "My Site"              # any name: becomes my-site (my-site.local, always lower case), title "My Site"
wsv site create shop --path D:\Projects\shop --domain shop.test   # any folder, any domain
wsv site create shop --https           # served at https://shop.local (http:// redirects)
wsv site create old --from D:\Backups\old.zip      # start from a backup (zip/.tar.gz/.tar.xz + .sql)
wsv site create copy --from C:\www\blog --sql D:\blog.sql   # start from a WordPress folder
wsv site create moved --from D:\Backups\site.wpress # start from an All-in-One WP Migration backup
wsv site https blog on|off             # switch an existing site to HTTPS or back
wsv site create legacy --php 8.3       # run it on PHP 8.3 (an installed one), in a pool of its own
wsv site php blog 8.3|default          # pin an existing site to a PHP version, or follow the active one
wsv site delete blog [-y]              # DB and user, Nginx config, hosts entry, files
wsv site wp-versions                   # WordPress releases site create can install

# MySQL root password (Windows Credential Manager)
wsv config mysql-password              # store it (and apply it to MySQL if needed)
wsv config mysql-password --delete

# The document root: where new sites go (saved as DOCUMENT_ROOT in wsv's .env)
wsv config document-root               # the folder, and where the setting comes from
wsv config document-root D:\Sites      # change it (made if missing); sites already made stay put
wsv config document-root --reset       # back to the default (C:/www)

# The local certificate authority of HTTPS sites
wsv config ca                          # where it is, whether it's trusted, when it expires
wsv config ca --trust | --untrust      # add it to / remove it from the trust store

# The supervisor (wsvd): keeps the services you start running
wsv supervisor status                  # what it keeps, restarts, recent events (exit 3 if not running)
wsv supervisor start | stop | restart  # the services keep running when it stops
wsv supervisor enable | disable        # start it with `stack start` and wsv-gui (or not)
wsv supervisor config --restart-crashed on|off   # off: it only notices and logs
```

Global flags, on every command:

- `--json`: JSON with a stable schema (errors too: `error` and `hint`), for scripts.
- `-v/--verbose`: more detail (paths, PIDs, ports, the watchdog, the MySQL server version).
- `-q/--quiet`: no output except errors; rely on the exit code (0 = success, 2 = usage error, 3 = a service is down).

Every error says what failed and prints a `fix:` line with the command to run. Without a terminal (or with `--json`/`-q`), wsv never prompts: it fails and names the flag to use.

### `site create` options

```pwsh
wsv site create blog --db-root-password <pass>  # MySQL root password
wsv site create blog --admin-user <user>        # WordPress admin (default: admin)
wsv site create blog --admin-password <pass>    # WordPress admin password (generated and shown once if none)
wsv site create blog --admin-email <email>      # WordPress admin email
wsv site create blog --title "My Blog"          # site title (default: the name as typed)
wsv site create blog --wp-version 7.0           # a WordPress branch (newest 7.0.x) or release (7.0.9); default latest
wsv site create blog --file-access site         # PHP may open only the site's folder and temp (open_basedir)
wsv site create blog --path D:\Projects\blog     # the site's folder: a new or empty one (default: <document root>\blog)
wsv site create blog --domain blog.test         # the host name it is served at (default: blog.local)
wsv site create blog --https                    # HTTPS with a certificate from wsv's local CA
wsv site create blog --php 8.3                  # an installed PHP version (default: the active one)
wsv site create blog --from <folder|archive>    # start from a WordPress folder, a backup or a .wpress (see below)
wsv site create blog --from <...> --sql <dump>  # the .sql/.sql.gz to import (default: the one inside)
wsv site create blog --skip-install             # finish the installer in the browser
wsv site create blog --skip-hosts               # don't touch the hosts file
wsv site create blog -y                         # no questions; UAC for the hosts file if needed

$env:WSV_WP_ADMIN_PASSWORD = '...'; wsv site create blog -y --admin-email me@blog.local
```

A chosen WordPress version stays put: wsv sets `WP_AUTO_UPDATE_CORE` to false in `wp-config.php`. With `latest`, WordPress updates itself as usual. `--file-access site` writes a `.user.ini` with `open_basedir` into the site folder (delete it to allow all files again); `site info` shows which one a site has.

**Folder and domain.** A site can live in any new or empty folder (not a drive root, not inside wsv's stack, config or data folders, and not in or around another site's folder) and be served at any host name with a dot (`shop.test`, `blog.example.local`; not an IP address or one another site uses). Interactively, `site create` shows the defaults and asks once whether to change them. wsv keeps a small record per site, `sites\<name>.json` in its data folder (`%LOCALAPPDATA%\wsv` on Windows, or `WSV_DATA_DIR`), with its folder, domain, title and creation time, so `site list`, `site info` and `site delete` find it wherever it lives. Only sites wsv made are listed: other folders in the document root are yours, and wsv never lists, changes or deletes them, so it can be a folder that holds other projects too. (A site made before wsv kept records is recognized by the Nginx config wsv wrote for it.) `site delete` removes what wsv made: a folder wsv created is deleted; an empty folder you picked is emptied but kept, and the confirmation says so.

### Start from a folder or backup

`--from` (or **Start from → Folder / Backup** in the app) makes the site from an existing WordPress instead of a fresh download:

- **A WordPress folder** is copied (the original is never changed). **A backup** is a zip, `.tar.gz` or `.tar.xz` of the files plus a database dump; it is extracted to a temporary folder in wsv's data folder. WordPress is found at the top or up to two folders down (`public_html\`, `wordpress\`).
- **An All-in-One WP Migration backup** (`.wpress`, under **Backup** in the app) holds only `wp-content` and the database, so wsv downloads the WordPress release it was exported from (checksum verified; the latest if that one can't be found) and lays the backup's `wp-content` over it. Its tables come back under the site's original table prefix (from `package.json`; the dump names them `SERVMASK_PREFIX_`), and wp-config.php is written new. Uncompressed and gzip-compressed backups work; password-encrypted, bzip2 and multisite ones are refused. Paths inside the backup that would leave `wp-content` are refused.
- **The dump** is the one `.sql` or `.sql.gz` next to WordPress (or one folder away from it), or the one named with `--sql`. Two or none: wsv asks you to name it. It is never copied into the site's folder, where Nginx would serve it.
- **The database**: wsv makes the site's own database and user as usual and imports the dump **as that user**, so a dump can't touch any other database. Statements for other databases or server settings (`CREATE DATABASE`, `USE`, `SET @@GLOBAL…`, `SQL_LOG_BIN`) and `DEFINER=` clauses are left out. The password travels in a temporary option file and the dump through stdin.
- **The address**: the old one (the dump's `home` option) is replaced by the new `http(s)://<domain>` in every value as it is imported: settings, links in posts, JSON-escaped block attributes (`https:\/\/…`) and PHP-serialized options, whose lengths are rewritten so they stay valid (nested ones too). Both `http://` and `https://` forms of the old address count, and only whole addresses (`old.com` doesn't match `old.com.au`).
- **wp-config.php**: its `DB_NAME`, `DB_USER`, `DB_PASSWORD` and `DB_HOST` point at the new database (`WP_HOME`/`WP_SITEURL` at the new address if set; `FORCE_SSL_ADMIN` off for an `http://` site); without one, a new one is written from `wp-config-sample.php` with the dump's table prefix.
- The site keeps its own WordPress version (a `.wpress` one: the release it names) and users (`--wp-version` and the installer options don't apply). Multisite networks are refused. `--domain`, `--path`, `--https` and `--file-access` work as usual; if a step fails, everything made is removed again.

`site create` asks all its questions first, then does the work. If a step fails (or you decline the UAC prompt for the hosts file), it removes what it already made: folder, database and user, Nginx config. The hosts file is written directly when possible; otherwise wsv runs itself elevated once. Interactively you can also copy the line to the clipboard or skip it.

### PHP version per site

`--php 8.3` (or **PHP version** under WordPress version in the app; **PHP** on a site's row switches an existing one, as does `wsv site php <name> <version>|default`) pins a site to a PHP minor version. Without a pin, a site runs on the active version and follows it when `wsv stack use php` changes it.

- **Which versions**: any installed one. `wsv stack install php --version 8.3 --no-activate` (or **Install only** on PHP's page in the app) downloads one without touching the active version. A pin is a minor version: the newest installed `8.3.x` runs the site, so a patch upgrade carries it along.
- **How it runs**: the default pool (ports 9000+, `php_backend`) serves the active version. Every other pinned version gets a pool of its own from its versioned folder (`C:/tools/php/php-8.3.37`) on fixed ports (8.3 → 18300+, 8.6 → 18600+; `PHP_WORKERS` each) with its own watchdog (log: `logs\php-watchdog-8.3.log`); on Linux and macOS it is a php-fpm master with `wsv-pool.conf`. A pool starts with PHP or as soon as a site needs it, and stops once no site uses it. `stack status` shows each pool under PHP with its sites; a pinned pool that is down makes PHP `degraded`.
- **Nginx**: a pinned site's server block passes PHP to `php_8_3`; `php-upstream.conf` maps that to the version's own pool, or to the default pool's workers while 8.3 is the active version. So `stack use php` only rewrites that file (and reloads Nginx); site configs stay as they are.
- **php.ini**: a pinned version's pool reads `php.ini` in its versioned folder, made on its first start from the active `php.ini` (extensions that version lacks disabled, `extension_dir` pointed at its own `ext\`). Edits there are kept.

### HTTPS

`--https` (or **Advanced → HTTPS** in the app) serves a site at `https://<domain>` on `127.0.0.1:443`; its `http://` address redirects there (302, so browsers don't remember it when you switch back). WordPress gets `https://` as its address, and the installer talks TLS to the local Nginx, checking the certificate against wsv's CA.

- **A local certificate authority**, made the first time a site uses HTTPS: an ECDSA P-256 key and a 10-year certificate in `ca\` in wsv's data folder (`%LOCALAPPDATA%\wsv`). The key file is readable only by you: anyone holding it could impersonate any website to your browsers. wsv adds the CA to your trusted roots: on Windows **Current User → Trusted Root Certification Authorities** (no administrator rights; Windows may ask you to confirm), on macOS the login keychain (it asks for your password), on Linux the system store through `sudo` (Debian/Ubuntu, Fedora/RHEL, Arch and openSUSE layouts). `wsv config ca` shows it; `--trust` and `--untrust` add or remove it.
- **Browsers**: Chrome and Edge use the Windows store. Firefox does too while `security.enterprise_roots.enabled` is on (its default); otherwise import the CA file (`wsv config ca` names it) under Settings → Privacy & Security → Certificates → View Certificates → Authorities. On Linux, Firefox and Chrome keep their own store (NSS): `certutil -d sql:$HOME/.pki/nssdb -A -t C,, -n wsv -i <CA file>`.
- **A certificate per site**, for its domain, valid 825 days (Apple's limit), next to its Nginx config (`sites\<name>\<name>.crt` and `.key`). Nginx renews it on start, restart or reload when fewer than 30 days remain, when the CA changed, or when it is missing.
- **Switching an existing site**: `wsv site https <name> on|off` (or **Use HTTPS / Use HTTP** on its row in the app) writes or removes the certificate, rewrites the server block, and for WordPress replaces the address throughout its database, as **Start from** does: settings, links in posts, serialized options (the MySQL root password is needed). wsv dumps the database first and loads that dump back if a later step fails. An older site without a record gets one, since that is where HTTPS is kept.
- `curl` on Windows checks certificate revocation by default, which a local CA doesn't offer: use `curl --ssl-no-revoke`. Browsers don't need that.

## Supervisor (`wsvd`)

An optional background process that keeps the services you start running. It is off until you turn it on (`wsv supervisor enable`, or **Start wsvd automatically** on the app's Settings page); then `wsv stack start`, the app's Start buttons and opening the app start it if it isn't running. `wsv supervisor start` starts it once.

- **What it keeps**: the services that run when it starts, plus every one started afterwards (`wsv stack start`, the app); a service you stop is no longer kept. wsv still starts and stops services itself (so prompts and elevation work as before) and tells wsvd; while a start, stop, restart or install is under way, wsvd leaves that service alone.
- **Restarts**: it checks every 2 s (every second while the app listens). A kept service that went down is restarted at once, then after 2, 4, 8 and 16 s while it keeps failing; after 5 restarts in 10 minutes it gives up until you start the service again (`stack status` and the app say so). With **restart** off (`wsv supervisor config --restart-crashed off`) it only notices and logs.
- **Status for the app**: while wsvd runs, the app takes the status from it instead of polling, and shows what it keeps and what it did.
- **Its log**: `%LOCALAPPDATA%\wsv\logs\wsvd.log` (also on the app's Logs page, tab **wsvd**). Settings are in `%LOCALAPPDATA%\wsv\settings.json`.
- **Stopping it** never stops the services. It runs from a copy, `%LOCALAPPDATA%\wsv\bin\wsvd.exe`, so it doesn't lock `wsv.exe`; after upgrading wsv, `wsv supervisor restart` runs the new version (`supervisor status` points it out).
- **Local only**: clients talk to it over a named pipe only your user can open, never from the network (a Unix socket with mode 0600 on Linux and macOS). Each data folder (`WSV_DATA_DIR`) has its own supervisor.
- **Cost**: about 2 MB of memory and under 1% of one core while it keeps three services (about 1.6% while the app listens, when the app itself drops from 2% to 0.5%).

## Desktop app (`wsv-gui`)

A native Windows app (Win32 and Direct2D through [NSH](https://github.com/longbridge/nsh), no web view) on the same core as the CLI. It is always dark: near-black neutral surfaces edged by thin hairlines, one violet accent (the purple-to-pink gradient stays on the brand mark), no shadows, its own title bar under Windows 11's caption buttons (snap layouts work), and Windows 11's Segoe Fluent Icons.

The window is a **control room**: a sidebar of everything wsv manages, and the selected one beside it under a header with its name, its state and its one main action (violet). Results arrive as toasts at the bottom right (a success goes away by itself; an error stays, with its `fix:` command and a copy button, and offers **Try again** or the service's logs), and every result also goes into the Overview's **Activity**. A running job shows in the header ("Installing PHP 8.5.1 · 62%", a thin progress line under it) and on its row, so nothing on the page moves.

- **Sidebar:** **Overview**; **Stack**, a row per service with its state dot and version (Start, Stop and Restart appear under the pointer), and "4 of 6" running; **Sites**, a row per site with its tile and a dot (green: served; amber: its PHP version is stopped or missing), and **+** for a new site; **Logs** and **Settings** at the foot, and above them **Update & restart** when a newer wsv is out: one press installs it (what's new is in Settings). Under 1200 points wide the versions go, under 900 only dots and tiles stay.
- **Overview:** the services as a table (state, version, ports, uptime; open Nginx or Mailpit, Restart, Stop, or Start; **Install** for one not installed), whether the supervisor keeps them running and where sites go; the sites with their addresses; the last results and supervisor events. The header has **Test Nginx config** (`nginx -t`, its output in a toast), **Start all** or **Stop all**, and **New site** (or **Install the stack** on a machine with nothing installed).
- **A service:** its state, folder and actions in the header (**Start** or **Install** is the main action while it is stopped or missing); its **Versions**: install a catalog release (checksum, activation) or switch to an installed one, whether a newer release exists, and for PHP **Install only** (a version sites can be pinned to); its **State** (ports, PIDs, uptime, problems, pinned PHP pools, whether wsvd keeps it) with **Logs**; its **Configuration** files to open or show in Explorer. MySQL's page also holds its **root password** (**Store password** checks it and changes MySQL's to it; **Forget**, after asking), as `wsv config mysql-password`.
- **A site:** its state, address, **WP Admin** and **Open site** in the header, and a **⋯** menu (Open site `Ctrl O`, WP Admin `Ctrl Shift O`, Open in VS Code, Open folder, Copy database credentials, Site logs, Delete site…). The **Site** card copies its address and database, opens its folder, pins its **PHP** version (Default or an installed one, switched at once), turns **HTTPS** on or off, and shows its file access; **Served by** lists Nginx, PHP and MySQL with their state, config and logs; **Details** is what `wsv site info` shows, with its Nginx config; **Delete site** asks first (database, folder, Nginx config, hosts entry). If no MySQL root password is configured, the page asks for it (optionally saving it to Credential Manager).
- **New site** (`Ctrl N`): any name ("My Site" → `my-site`), WordPress version (Latest, recent branches, or any typed), PHP file access, the folder (follows the name until changed; **Change…** picks one), the PHP version, and under **Advanced** the domain and HTTPS; a generated admin password (shown with the username on the new site's page, with copy buttons, until you press **I've saved it** or quit wsv; it isn't stored); **Start from** New, Folder or Backup (checked as you type). The name, folder and domain are checked as you type. A created site opens on its own page.
- **Logs:** the end of each service's logs and the supervisor's, read again every second while the page is open; open the file or show it in Explorer. A service's **Logs** link opens it here on that service.
- **Settings** (`Ctrl ,`): updates; the supervisor (wsvd): Start, Stop, Restart, Open log, **Start wsvd automatically**, **Restart services that stop unexpectedly**, its recent events; the **local certificate authority** (**Trust** / **Make and trust**, **Remove trust**, **Show file**); where wsv keeps its files, and the **document root** (**Change…**, **Use default**; locked while `DOCUMENT_ROOT` is set).
- **Keys:** `Ctrl 1` Overview, `Ctrl N` new site, `Ctrl ,` Settings, `Ctrl O` / `Ctrl Shift O` open the selected site / its admin.
- **Tray icon:** a dot that is green when everything runs, amber when some does, grey when nothing does; its tooltip names each service's state; its menu toggles each service, starts or stops all, opens a site in the browser (**Sites**, up to 15; **All sites…** opens the app), opens the window or quits. Closing the window keeps wsv in the tray.

```pwsh
wsv-gui            # opens the window (a second launch brings it forward)
wsv-gui --hidden   # starts in the tray only, e.g. at login
```

If the app ever closes unexpectedly, the reason is in `%LOCALAPPDATA%\wsv\logs\wsv-gui-crash.log`.

One job runs at a time (services depend on each other); its progress shows above the page and its result in a notice below. The app uses about 72 MB of private memory, about 2% of one core while the window is shown and about 0.5% while only the tray icon is (the status is then read every 5 s), or while wsvd pushes the status. The binary is about 10 MB. It reads the same environment and `.env` as the CLI.

## Stack Versions & Upgrades

Each stack lives under its base folder (e.g. `C:/tools/php`):

- `php-8.6.0`: a pristine copy of a specific version (as downloaded; plus its own `php.ini` once a site is pinned to it)
- `php-default`: the **active** version (a copy of a versioned folder plus your config)
- `php-blueprint`: optional template configs applied on a fresh install

Target versions are listed in the stack catalog, [`catalog/stacks.json`](catalog/stacks.json) (schema 2), which is built into the binaries. Each stack has a list of releases with one build per platform (`windows-x86_64`, `linux-x86_64`, `linux-aarch64`, `macos-…`). A build is one archive (`url` + `sha256`) or several, extracted into the same folder. `default` names the release to install; on a platform that release has no build for, the newest one that has a build is used. `system` describes how to use the copy a Linux package manager installed instead (Nginx, Redis and Valkey, which have no official Linux builds):

```json
"php": {
	"default": "8.6.0",
	"versions": [
		{ "version": "8.6.0", "builds": {
			"windows-x86_64": { "url": "https://downloads.php.net/...", "sha256": "d4783fff..." } } },
		{ "version": "8.5.8", "builds": {
			"linux-x86_64": [
				{ "url": "https://dl.static-php.dev/.../php-8.5.8-cli-linux-x86_64.tar.gz", "sha256": "..." },
				{ "url": "https://dl.static-php.dev/.../php-8.5.8-fpm-linux-x86_64.tar.gz", "sha256": "..." } ] } }
	]
}
```

wsv validates the whole catalog (every platform) when a command needs it and refuses a release with a non-HTTPS URL, a malformed `sha256`, an unknown platform, a duplicate version, or a `default` that matches no release. Archives can be zip, `.tar.gz` or `.tar.xz` (recognized by their first bytes); tar entries keep their Unix permissions minus setuid/setgid, and symbolic links must stay inside the folder. `wsv stack install` reports when a newer version is available; `--force` upgrades, and `--version <ver>` installs another catalog release (`8.4` = newest 8.4.x):

1. Downloads the archive with a progress bar (HTTPS only, redirects included; a broken connection is picked up where it stopped, and if it stays away, the next try continues the part that arrived), refuses it if its SHA-256 doesn't match, and extracts a clean `<stack>-<version>` folder (in parallel, refusing entries that would land outside it). A version wsv already downloaded is reused (`--force` downloads it again).
2. Stops the stack if running (all but MySQL) and backs up `-default` to `-default.bak-<timestamp>`. MySQL must be stopped first (`wsv stack stop mysql`): wsv refuses to upgrade a running MySQL.
3. Copies the new version into `-default` and restores your config/data (PHP: `php.ini` · Nginx: `conf/` · MySQL: `my.ini` and `data/` · Redis: `redis.conf` and `data/` · Valkey: `valkey.conf` and `data/` · Mailpit: `data/`). On a MySQL version change, `my.ini` and `data/` are *copied*, so `mysql-default.bak-*` is a complete pre-upgrade install; to go back, stop MySQL and rename that folder to `mysql-default`.
4. For PHP, reconciles `php.ini` with the new version (see below).
5. Restarts the stack if it was running.

If activation fails, the previous `-default` folder (with your config/data) is restored automatically, or left untouched if it couldn't be moved aside (the error names the locked file), and a stopped Nginx/PHP is started again. Delete the `.bak-*` folder once you've verified the upgrade.

### Keeping the stacks current

wsv only installs what its catalog lists, each release with its SHA-256, so the catalog is the trust anchor and nothing installs by itself. Each stack's `upstream` entry in the catalog names where its releases are announced:

| Stack | Upstream |
|---|---|
| Nginx | nginx.org's download page (mainline) |
| PHP (Windows) | windows.php.net's `releases.json` |
| PHP (Linux, macOS) | the static-php builds |
| MySQL | the mysql-server tags. Only the LTS lines the catalog lists are followed (8.4, the default, and 9.7), not innovation releases; a new LTS line is added with `-Add` |
| Redis and Valkey | their Windows builds' GitHub releases |
| Mailpit | its GitHub releases |

```pwsh
wsv stack outdated [stack]   # per stack: active version, a newer one in this wsv's catalog, newer ones upstream
wsv stack outdated --json    # stable schema: { ok, up_to_date, stacks: [{ stack, active, catalog, install, upstream, source }] }
```

A newer release in the catalog installs with `wsv stack install <stack> --version <it>` or the GUI's **Install**. A service's **Versions** card in the app says which case applies: up to date, a newer version to install, or a newer upstream release that arrives with the next wsv update.

Maintainers bring the catalog up to date with a script:

```pwsh
pwsh scripts/update-catalog.ps1 -DryRun          # what is behind
pwsh scripts/update-catalog.ps1                  # download, hash and bump every branch that is behind
pwsh scripts/update-catalog.ps1 -Add mysql=9.7.4.1   # add a new branch (URLs made from the newest listed release)
pwsh scripts/update-catalog.ps1 -Stack php,nginx      # only some stacks
```

For each branch the catalog lists, the script swaps the new version into the newest release's URLs. It then downloads each build over HTTPS, hashes it and replaces the old release. A build missing upstream (a 404) keeps the old release for that platform. Run the tests, then release (see [Releases](#releases)). Users get the new catalog through the app's updater.

### Switching Versions

Several versions of a stack can be installed side by side as pristine `<stack>-X.Y.Z` folders. `wsv stack use` makes one of them active without downloading anything, using the same steps 2–5 as an upgrade. `-default` stays a real folder, and there is **one config** (`php-default/php.ini`) that follows you across versions. When switching PHP, `php.ini` is reconciled in both directions, so switching back and forth keeps the same extensions loaded:

- Extensions the version doesn't ship are commented out with `; disabled by wsv: …` (e.g. `imap` on PHP ≥ 8.4) and re-enabled when you switch to a version that has them.
- OPcache is built into PHP ≥ 8.5: `zend_extension=opcache` is disabled there and enabled (or added) on older versions.
- An `extension_dir` pointing at another version's folder is pointed back at `php-default/ext`.

After a successful `use`, the `-default` backup is deleted if it's byte-identical to the previous version's folder; otherwise (e.g. you dropped an extra DLL into `ext/`) it's kept. MySQL backups are always kept.

#### MySQL 8.4 to 9.7, and back

MySQL has two LTS lines in the catalog: 8.4 (the default) and 9.7. The first start of 9.7 upgrades `data/` in place, and 8.4 can't read it afterwards. So wsv treats the two directions differently:

- **To 9.7** (`wsv stack install mysql --version 9.7`, `wsv stack use mysql 9.7`, or **Install**/**Activate** in the app): wsv explains this first, names a `mysqldump` command that backs up every database, and goes on only when you agree (`--yes` in scripts). It also warns about a `my.ini` setting 9.7 would not start with (`mysql_native_password`). `mysql-default.bak-<time>` keeps the 8.4 install with a copy of its data.
- **Back to 8.4**: refused, as it would leave MySQL unable to start. If the backup folder is still there, the error gives the commands that put it back; changes made on 9.7 are not in it.

A patch release of the same line (8.4.13 to 8.4.14) installs without the question. Updates never move you to 9.7 on their own: an 8.4 install is only offered newer 8.4 releases.

## Configuration

Settings come from environment variables, or from `%LOCALAPPDATA%\wsv\.env` (copy [`.env.example`](.env.example) there; `WSV_ENV_FILE` points elsewhere). Real environment variables take precedence.

| Variable                                                  | Default                   | Purpose                                    |
| --------------------------------------------------------- | ------------------------- | ------------------------------------------ |
| `NGINX_PATH`, `PHP_PATH`, `MYSQL_PATH`, `REDIS_PATH`, `VALKEY_PATH`, `MAILPIT_PATH` | `C:/tools/<stack>` | Stack base folders                |
| `NGINX_CONFIG_PATH`, `PHP_CONFIG_PATH`, `MYSQL_CONFIG_PATH` | `C:/ProgramData/<stack>` | Config folders                             |
| `DOCUMENT_ROOT`                                           | `C:/www`                  | Where sites are created (`wsv config document-root` writes it to `.env`) |
| `PHP_WORKERS`                                             | `4`                       | PHP FastCGI worker processes (1–32)        |
| `WSV_MYSQL_ROOT_PASSWORD`                                 | –                         | MySQL root password                        |
| `WSV_WP_ADMIN_PASSWORD`                                   | –                         | WordPress admin password for `site create` |
| `WSV_HOSTS_FILE`                                          | the system hosts file     | Hosts file to edit                         |
| `WSV_DATA_DIR`                                            | `%LOCALAPPDATA%/wsv`      | wsv's own files and logs                   |
| `WSV_ENV_FILE`                                            | `<WSV_DATA_DIR>/.env`     | `.env` file to read                        |
| `NO_COLOR`                                                | –                         | Disable colors                             |

Prefer the environment variables (or Credential Manager) over `--db-root-password` / `--admin-password`: command-line arguments are visible to other processes and end up in shell history.

## How the Stack Runs

- **Local only**: Nginx listens on `127.0.0.1:80` (and `127.0.0.1:443` once a site uses HTTPS; `stack status` then shows both), Redis, Valkey and Mailpit only on `127.0.0.1`, and MySQL binds both its classic (3306) and X Protocol (33060) ports to `127.0.0.1`, so nothing is reachable from your network. Older configs are updated automatically when Nginx or MySQL starts.
- **No console windows**: services start in the background with no console, in their own process group, outside the terminal's job, and without inheriting wsv's handles, so closing the terminal doesn't stop them.
- **PHP workers**: `php-cgi` on Windows handles one request at a time, so wsv runs a pool of `PHP_WORKERS` processes on ports 9000, 9001, … behind an Nginx `upstream` (`C:/ProgramData/nginx/php-upstream.conf`). A watchdog restarts crashed workers. It runs from `%LOCALAPPDATA%\wsv\bin\wsv-php-watchdog.exe` (a copy of `wsv.exe` or `wsv-gui.exe`), its workers die with it, and its log is `%LOCALAPPDATA%\wsv\logs\php-watchdog.log`. Sites pinned to another PHP version get pools of their own (see *PHP version per site*).
- **Safe config changes**: `site create`/`delete` validate the Nginx config (`nginx -t`) and reload gracefully; an invalid config never takes the running Nginx down.
- **Redis** (optional, [redis-windows](https://github.com/redis-windows/redis-windows) build): `127.0.0.1:6379`, protected mode on. Your settings go in `C:/tools/redis/redis-default/redis.conf`; wsv's command line pins `bind`, `port`, `dir` (`data/`) and `logfile` (`logs/redis.log`). Stopped with `SHUTDOWN`, which saves `data/dump.rdb`.
- **Valkey** (optional, [valkey-windows](https://github.com/valkey-windows/valkey-windows) build): the BSD-licensed fork of Redis, a drop-in replacement on the same `127.0.0.1:6379` (Redis clients and WordPress object-cache plugins work unchanged), protected mode on. Settings in `C:/tools/valkey/valkey-default/valkey.conf`; the same pinned options as Redis, logging to `logs/valkey.log`. Install one or the other: they can't both listen on 6379, so with both installed, `wsv stack start` (and **Start all**) starts Valkey only; `wsv stack start redis` still starts Redis once Valkey is stopped.
- **Mailpit** (optional, [axllent/mailpit](https://github.com/axllent/mailpit)): catches mail sent to SMTP `127.0.0.1:1025` (point WordPress's SMTP there); the inbox is at <http://127.0.0.1:8025>. Messages are kept in `C:/tools/mailpit/mailpit-default/data/mailpit.db`, the log in `logs/mailpit.log`.
- **Clean shutdowns**: Nginx stops with `nginx -s quit`; MySQL with `SHUTDOWN` (using the stored/env root password, or an empty one). A force-kill is a last resort and only ever targets processes from wsv's own install folders.
- **Only its own processes**: status, start and stop look at the executable path, so an `nginx.exe`, `php-cgi.exe` or `mysqld.exe` from another install is reported as "not managed by wsv" instead of being mistaken for (or killed as) wsv's. Start refuses if another program already holds the port.
- **WordPress**: the download is verified against wordpress.org's published SHA-1, the security keys/salts in `wp-config.php` are generated locally, and the installer is posted to 127.0.0.1 with the site's `Host` header (over TLS to port 443 for an HTTPS site), so it doesn't depend on the hosts file. If MySQL listens on a port other than 3306, `wp-config.php` gets `DB_HOST 127.0.0.1:<port>`.
- **No helpers**: processes, ports, Windows services and the credential store are read through the Win32 API; no PowerShell, WMI or VBScript.

## MySQL Password

When a MySQL root password is needed, wsv resolves it in this order:

1. **CLI flag** (`--db-root-password`), highest priority
2. **Environment variable** (`WSV_MYSQL_ROOT_PASSWORD`)
3. **Windows Credential Manager**, stored with `wsv config mysql-password` (entry `wsv:mysql-root`; `--password-stdin` and `-y` for scripts)
4. **Interactive prompt**, with an option to save it

The password is never passed on a command line: wsv hands it to the `mysql` client through a temporary per-user option file that is deleted right after each query. The client connects to `127.0.0.1` with UTF-8, on the port from `my.ini`.

## MySQL as a Windows Service

wsv manages the MySQL in `C:/tools/mysql/mysql-default`. If that install is registered as a Windows service (e.g. via `mysqld --install`), `wsv stack start|stop|restart mysql` controls it through the service manager, which requires an administrator terminal (otherwise the error gives the `net start`/`net stop` command). A normal terminal still sees it as running.

A MySQL service running from any other location is not managed by wsv; if one holds the MySQL port, wsv tells you how to stop and disable it.

## Linux

The `wsv` CLI runs on Linux too (x86_64 and aarch64; the desktop app is Windows-only; a Linux/macOS version is intentionally on hold). Everything lives in your home folder, so nothing needs root except the hosts file and port 80:

| What | Where |
|---|---|
| Stacks | `~/.local/share/wsv/<stack>` (`$XDG_DATA_HOME`) |
| Shared config | `~/.config/wsv/<stack>` (`$XDG_CONFIG_HOME`) |
| Sites | `~/www` |
| wsv's logs and `.env` | `~/.local/share/wsv` |

- **Downloads**: PHP from the [static-php-cli](https://github.com/crazywhalecc/static-php-cli) "bulk" builds (`php` and `php-fpm`, extensions built in, including mysqli, gd, intl, opcache), MySQL from the official generic tarballs, Mailpit from its official builds.
- **System installs**: Nginx and Redis or Valkey come from your package manager (`sudo apt install nginx redis-server`, or `valkey-server`). `wsv stack install nginx` copies the system's program into `~/.local/share/wsv/nginx/nginx-<version>` and runs it with wsv's own prefix and config, never `/etc/nginx` or the distribution's service (stop that one: `sudo systemctl disable --now nginx`). After the package manager updates it, `wsv stack install nginx --system --force` takes the new one. `--system` also works for stacks that have a download.
- **PHP** runs as php-fpm: one master on `127.0.0.1:9000` with `PHP_WORKERS` workers (php-fpm restarts crashed ones itself, so there is no watchdog). Its settings are `php.ini` and `php-fpm.conf` in `php-default`, its logs in `php-default/logs/`.
- **Port 80**: Linux lets only root use ports below 1024. Allow wsv's Nginx once with `sudo setcap cap_net_bind_service=+ep ~/.local/share/wsv/nginx/nginx-default/nginx` (again after each Nginx install or switch), or every program with `sudo sysctl -w net.ipv4.ip_unprivileged_port_start=80`. `wsv stack start nginx` tells you when this is needed.
- **MySQL** needs `libaio`, `libnuma` and, for the `mysql` client, `libncurses` (Ubuntu: `sudo apt install libaio1t64 libnuma1 libncurses6`).
- **Hosts file**: `site create` edits `/etc/hosts` through `sudo` (in a terminal) or `pkexec`.
- **MySQL password**: stored in the Secret Service (GNOME Keyring, KWallet). Without one (e.g. WSL or a server), use `WSV_MYSQL_ROOT_PASSWORD`.

Build it on Linux with `cargo install --path crates/wsv-cli --locked`, or from Windows as one static binary that runs on any distribution: `rustup target add x86_64-unknown-linux-musl`, then `cargo build --release -p wsv-cli --target x86_64-unknown-linux-musl --config 'target.x86_64-unknown-linux-musl.linker="rust-lld"'`.

## macOS

The `wsv` CLI runs on macOS (Apple silicon and Intel; the desktop app is Windows-only; a Linux/macOS version is intentionally on hold), with the same per-user folders as Linux (`~/.local/share/wsv`, `~/.config/wsv`, `~/www`). Install it with `cargo install --path crates/wsv-cli --locked`.

- **Downloads**: PHP 8.5/8.4 from the static-php-cli bulk builds (php-fpm, as on Linux), MySQL from Oracle's macOS tarballs, Mailpit from its official builds. Oracle's last Intel build of MySQL 8.4 is **8.4.11**, so Intel Macs get that; Apple silicon gets the newest.
- **Homebrew**: Nginx and Redis (or Valkey) come from Homebrew (`brew install nginx redis`, or `valkey`); `wsv stack install nginx` copies the program from `/opt/homebrew` (or `/usr/local` on Intel) and runs it with wsv's own config, never Homebrew's service.
- **Nginx runs as root**: macOS lets only root listen on `127.0.0.1:80` (any user may use port 80 on all addresses, which wsv never does). `wsv stack start|stop|restart nginx` therefore runs Nginx through `sudo` (or the macOS password dialog without a terminal); its workers run as you, so they can read `~/www`, and its logs stay yours.
- **Sites** get two hosts entries, `127.0.0.1` and `::1`, and Nginx also listens on `[::1]:80`: macOS asks Bonjour about `.local` names, and without an IPv6 entry each lookup waits about 5 seconds.
- **Hosts file**: edited through `sudo` (in a terminal) or the macOS password dialog.
- **MySQL password**: stored in the login keychain.

The `macOS` GitHub Actions workflow runs the tests and a full stack run (install, start, a WordPress site, delete, stop) on Apple silicon and Intel runners.

## Development

The Cargo workspace: `crates/wsv-core` (all logic; OS code only in `src/platform/`), `crates/wsv-cli` (the `wsv` binary: clap and output) and `crates/wsv-gui` (the desktop app). See [AGENTS.md](AGENTS.md) for the rules and [.agents/plans/RUST_REWRITE_PLAN.md](.agents/plans/RUST_REWRITE_PLAN.md) for the plan.

```pwsh
cargo run -p wsv-cli -- stack status
cargo run -p wsv-gui
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
pwsh scripts/bench.ps1          # hyperfine; needs `scoop install hyperfine`
```

### Releases

The workspace's `version` in `Cargo.toml` is the release's version, so bump it first. Then, from a clean tree:

```pwsh
pwsh scripts/release.ps1 -NoPublish   # build, pack and sign into dist\<version> in the build folder
pwsh scripts/release.ps1              # ...and publish GitHub release v<version> on ultrafastwork/wsv
```

The script builds both binaries and packs `wsv-<version>-windows-x86_64.zip`, which holds `wsv\` with the executables, `.wsv-app` (marking a folder the updater may replace), `LICENSE.md` and `README.md`. It then writes `latest.json` with `nsh update-manifest`, signed with the release key (`nsh keygen`; the secret stays in `%USERPROFILE%\.wsv-release\wsv.secret`, or the path in `WSV_RELEASE_KEY`, and is never committed or passed in a command line), and uploads all three files. Back up that secret key offline: without it, installed copies can't be updated, and a new key needs a new app version that users install by hand.

Speed (hyperfine, this machine): `stack status` takes about 26 ms with everything up, `stack list` and `site list` about 13 ms, and `--version` about 10 ms (the Windows process-start floor). The Node.js version this replaced took 720 ms, 158 ms and 147 ms. The CLI binary is about 4.8 MB.

## License

wsv is [fair source](https://fair.io): it is licensed under the [Functional Source License 1.1, with Apache 2.0 as the future license](LICENSE.md) (FSL-1.1-ALv2). You may use it, at work too, and read, modify and redistribute it for any purpose except a competing commercial product or service. Each release also becomes available under the Apache License 2.0 two years after it is published.
