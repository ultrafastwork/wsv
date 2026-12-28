# WSV Rust Rewrite Plan

This is the master plan for replacing the Node.js CLI with a Rust project that provides **both a CLI and a GUI**.
It spans several sessions. Each session does the next unfinished phase, ticks its checklist here, and records
progress in `.agents/tasks/PROGRESS_HANDOFF.md`.

## Goal and priorities

WSV manages a local web stack: **Nginx, PHP, MySQL**, and later a few other services (Redis, Mailpit and similar).
Priorities, in order:

1. **The outcome:** starting, stopping, checking, installing and switching services, plus creating sites, must be correct and reliable.
2. **Performance:** fast startup, fast commands, low memory use, small binaries.
3. **Both a CLI and a GUI** built on one shared core.
4. **Cross-platform:** Windows first; macOS and Linux are goals, so never hardcode Windows assumptions outside the platform module.

The CLI does **not** need to look like `@clack/prompts`. It must be powerful, nicely designed, very fast, and built on actively maintained crates.

## Decisions already made (do not reopen these)

| Topic | Decision |
|---|---|
| Language | Rust (stable, latest toolchain; 1.100.0 was installed as of 2026-11-21) |
| Structure | Cargo workspace: `wsv-core` (all logic) + `wsv-cli` + `wsv-gui` |
| GUI framework | **NSH** (https://github.com/longbridge/nsh, Apache-2.0). It uses native backends (Win32/Direct2D, AppKit, GTK 4). FerroUI is the only fallback; Whisker is ruled out (pre-alpha, Windows desktop unconfirmed), and so are webview-based frameworks such as Tauri (a WebView2 runtime costs far more memory than a native UI, and Tauri is built on `tokio`). Keep the core free of any GUI code so the GUI framework can be swapped. |
| CLI arguments | `clap` 4 (derive) + `clap_complete` |
| Prompts | `inquire` |
| Progress and spinners | `indicatif` |
| HTTP downloads | `ureq` 3 (synchronous, no async runtime), with `sha2` for checksums; `zip` (deflate) plus `tar` with `flate2`/`lzma-rust2` for `.tar.gz`/`.tar.xz`. TLS is rustls with the **graviola** crypto provider (`rustls-graviola`, pure Rust) on every OS, set per ureq agent (Phase 7b-1; ring was dropped: last release 2025-03 and it needs a C compiler for cross checks). (`native-tls` was ruled out: no release in the last 6 months as of 2026-11.) `wsv-gui` still pulls ring through NSH's own ureq (Windows only). |
| Colors and styling | `anstream` / `anstyle` (respect `NO_COLOR`, turn off when output is piped) |
| Tables | `comfy-table` |
| MySQL queries | `mysql` crate (synchronous) or another maintained synchronous driver; only for commands that run real queries |
| Secrets | `keyring` crate (Windows Credential Manager / macOS Keychain / Secret Service), replacing `src/scripts/credential-manager.ps1`. Since `keyring` 4 this means `keyring-core` plus one store crate per OS (`windows-native-keyring-store` on Windows), which is what `keyring` 4 itself recommends for applications. |
| Async | **No `tokio` in the CLI path.** Use `std::thread::scope` for parallel work. |

Before adding any crate, confirm on crates.io that it had a release within the last ~6 months, and use its newest version, including major versions.

## Directory layout

The work happens **in this repo (`C:\tools\wsv`)**, next to the existing Node code:

```
C:\tools\wsv\
├── Cargo.toml                 # NEW: [workspace], shared [workspace.dependencies], release profile
├── rust-toolchain.toml        # NEW: channel = "stable"
├── crates/
│   ├── wsv-core/              # NEW: library. All logic lives here.
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── config.rs      # paths, env overrides (NGINX_PATH, PHP_PATH, MYSQL_PATH, DOCUMENT_ROOT, PHP_WORKERS), .env loading
│   │       ├── catalog.rs     # stacks.json parsing + validation (HTTPS only, sha256 is 64 lowercase hex, versions unique, default exists)
│   │       ├── service/       # Service trait, def.rs (the service table), generic.rs (data-driven: Redis, Mailpit), probe.rs, nginx.rs, php.rs, mysql.rs
│   │       ├── install.rs     # download, sha256 verify, extract to temp, atomic activate, rollback
│   │       ├── versions.rs    # list/use installed versions, backups, config carry-over
│   │       ├── site/          # create/delete/list/info, nginx server blocks, WordPress, DB/user
│   │       ├── hosts.rs       # hosts-file editing (with elevation)
│   │       ├── secrets.rs     # keyring
│   │       ├── process.rs     # spawn hidden, PID tracking, "managed" vs "foreign" processes, kill, wait
│   │       └── platform/      # the ONLY OS-specific code: windows.rs, macos.rs, linux.rs
│   ├── wsv-cli/               # NEW: binary named `wsv`. Thin layer: clap + output formatting.
│   └── wsv-gui/               # Phase 5: NSH app, binary `wsv-gui` (calls wsv-core only)
├── scripts/bench.ps1          # hyperfine benchmarks (pwsh)
├── catalog/stacks.json        # the catalog, embedded with include_str! (moved from src/stacks.json in Phase 6)
└── .agents/                   # plans, handoffs, prompts
```

The Node implementation (`index.js`, `src/`) was the reference behavior until Phase 6 deleted it; it is in git history
before the Phase 6 commit. Since Phase 6 the global `wsv` and `wsv-gui` are the Rust binaries, installed with
`cargo install --path crates/<crate> --locked` into `%USERPROFILE%\.cargo\bin` (plus a Start Menu shortcut `wsv` for the GUI).

## The live stack: protect it

The user's real stack is installed at `C:/tools/nginx`, `C:/tools/php` and `C:/tools/mysql`, with configs in `C:/ProgramData/{nginx,php,MySQL}` and sites in `C:/www`.

- Read-only commands (`status`, `list`, `info`) may run against the real stack.
- `start`/`stop`/`restart` against the real stack: ask the user first, every time (the user's decision, 2026-12-28; they work with it daily). Leave services in the state you found them.
- **`install`, `use`, `site create` and `site delete` must be tested against a sandbox first.** Override the env vars to point at `C:\tools\wsv-sandbox\...`. The core must support those overrides, including the config directories. Never delete or overwrite anything under the real paths during testing without asking the user.

## Feature parity checklist

The Node code is the specification. Read the matching file under `src/` before porting each item, and keep its safety checks.

**Stack (`wsv stack ...`):**
- [x] `status [nginx|php|mysql]`: all services checked in parallel. Check the process, the port (nginx 80, php 9000.., mysql 3306) and, for MySQL, the protocol greeting (read the server's greeting message; no driver needed). Detect "foreign" processes (same executable running outside the managed directory) and MySQL Windows services (`src/utils/mysql-util.js`).
- [x] `start [svc]`, `stop [svc]`, `restart <svc>`: spawn with no console window (`CREATE_NO_WINDOW` / `DETACHED_PROCESS`, which replaces `RunHiddenConsole.exe` and `run-hidden.vbs`); run `nginx -t` before starting; graceful shutdown before killing; wait for ready/stopped with timeouts.
- [x] PHP: N FastCGI workers (`PHP_WORKERS`, 1–32, default 4) on consecutive ports from 9000, plus the watchdog that respawns dead workers (`src/utils/php-watchdog.js`, `php-util.js`).
- [x] MySQL: make sure `my.ini` binds to loopback (`ensureMyIniLoopback`); stop through a proper shutdown using the root password; handle Windows service control. (Service control goes through the SCM API. Phase 4 tested it live with a temporary sandbox service, `C:\tools\wsv-sandbox\scm-test.ps1`: start/stop/restart elevated, plus the non-admin view and the "administrator needed" errors.)
- [x] Nginx: shared config, config migration, reload (`src/utils/nginx-util.js`). (Shared config, migration and `nginx -t` are done in Phase 1 and match Node byte for byte. `reload` (validate, `nginx -s reload`, or start if stopped) is done in Phase 3.)
- [x] `install [stack] [--version <spec>] [--force]`: HTTPS only; check sha256 against the catalog; extract into a temp folder; activate atomically; roll back on failure; carry over the `stack-blueprint` configs (`src/commands/stack/install.js`, `archive-util.js`). (Phase 2: `wsv-core/src/install/`. The php.ini reconcile, my.ini and nginx.conf edits are hand-ported from the Node regexes, line by line, with unit tests.)
- [x] `list [stack]`: installed and available versions, with `*` marking the active one.
- [x] `use <stack> [version]`: back up `stack-default`, copy the version in, carry over config/data, skip redundant backups (`src/commands/stack/use.js`, `stack-version-util.js`). (Phase 2: `wsv-core/src/versions.rs`.)

**Sites (`wsv site ...`):**
- [x] `list`, `info <name>`
- [x] `create <name>`: validate the name; create the DB and user (parameterized queries); generate the nginx server block; download WordPress, write `wp-config.php` with fresh salts, install WordPress; add a hosts entry (asking for elevation if needed). Flags: `--db-root-password`, `--admin-user`, `--admin-password`, `--admin-email`, `--skip-install`, `--skip-hosts`, `-y`. (Phase 3: `wsv-core/src/site/`. Also `--title`. SQL values go to the server as hex literals and are bound with `PREPARE ... EXECUTE USING ?`; statements that need literals (`IDENTIFIED BY`, database names) are built on the server with `QUOTE()`. The server block is byte-identical to Node's.)
- [x] `delete <name>`: drop the DB and user, remove the config, remove the hosts entry (`--db-root-password`, `--skip-hosts`, `-y`).

**Config:**
- [x] `config mysql-password [--delete]`: set the root password and store it in the OS keyring. (Phase 3: `keyring-core` + `windows-native-keyring-store`, same `wsv:mysql-root` generic credential and UTF-16 blob as Node, checked both ways. Also `--password-stdin` and `-y` for scripts.)

**Environment:** `WSV_MYSQL_ROOT_PASSWORD`, `WSV_WP_ADMIN_PASSWORD`, `PHP_WORKERS`, path overrides, `.env` loading (`src/env.js`).

**Interactive mode:** running `wsv` with no arguments in an interactive terminal opens a menu (`src/menus/*`) built with `inquire`. (Phase 3: done; without a terminal, `wsv` prints the help and exits 2.)

## CLI design requirements

- Output is short and aligned by default: one line per service with a colored ●/○, the version, port(s), process IDs and uptime. `-v` adds detail, `-q` prints nothing.
- `--json` on every command, with a stable schema. The GUI and scripts may rely on it.
- `-y/--yes` everywhere a confirmation exists. In a non-interactive terminal, never prompt; fail with a clear message instead.
- Exit codes: 0 means success; non-zero means failure. `status` returns non-zero if any requested service is down.
- Every error states what failed, why, and the exact command that fixes it.
- Shell completions: `wsv completions <pwsh|bash|zsh|fish>`.
- Passwords must never appear in process arguments that the Rust code passes to child processes. Warn when they are given as flags; prefer env vars or the keyring.

## Performance requirements

Release profile in the root `Cargo.toml`:

```toml
[profile.release]
lto = "fat"
codegen-units = 1
strip = true
panic = "abort"
opt-level = 3
```

Budgets, measured with `hyperfine --warmup 5` on this machine. `scripts/bench.ps1` (pwsh) compares against `node index.js`:

| Command | Budget |
|---|---|
| `wsv --version`, `wsv --help` | < 5 ms (not reachable here: a hello-world `.exe` takes ~10 ms to start on this machine; wsv adds < 1 ms on top) |
| `wsv stack status` (all up) | < 50 ms |
| `wsv stack status` (all down) | < 250 ms (limited by connect timeouts) |
| `wsv stack list` | < 20 ms |

Rules: load the catalog only when a command needs it; no async runtime; parallel health checks with short timeouts; no heavy dependencies for small tasks. Record the release binary size in the handoff.

## Quality gates (every phase)

- `cargo fmt --all --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test --workspace`. Core logic gets unit tests: catalog validation, version matching, server-block generation, hosts-file editing on strings, site-name validation.
- Run the real commands against the stack or the sandbox and compare with the Node output and behavior.
- Run the benchmark script and record the numbers in the handoff.

## Phases

Each session does the **next unfinished phase**, ticks it here, then commits and pushes as described in `AGENTS.md`.

- [x] **Phase 0: Scaffold.** Workspace, the three crate folders (`wsv-gui` is a stub `main` for now), toolchain file, release profile, `.gitignore`, `scripts/bench.ps1`. Update `AGENTS.md` with the Rust rules: cargo commands, crate choices, the "no tokio in the CLI" rule, quality gates, the new directory layout, and that the clack/pnpm rules apply only to the legacy Node code. Update `README.md` with a "Rust rewrite (in progress)" section.
- [x] **Phase 1: Core + `stack status/start/stop/restart`.** `config`, `catalog`, `process`, `platform/windows`, the `Service` trait, and nginx/php (with the watchdog)/mysql. CLI with `--json`, `-v`, `-q`. Benchmarks against Node.
- [x] **Phase 2: `stack install/list/use`.** Safe installs and version switching, tested in the sandbox.
- [x] **Phase 3: Sites + config.** `site list/info/create/delete`, hosts editing with elevation, keyring, WordPress, the interactive menu, completions.
- [x] **Phase 4: Parity sign-off.** Went through the checklist command by command against Node (real stack for status/list/info/start/stop/restart, sandbox for the rest) and fixed the gaps. Known items: (1) **Decided and done:** on a MySQL version change, `my.ini` and `data/` are now *copied* into the new install, so the `mysql-default.bak-*` folder is a complete pre-upgrade install; going back = stop MySQL and rename it to `mysql-default` (tested). A reinstall of the same version still moves them. (2) **Fixed:** processes that have already exited are dropped from the snapshot, so they never count as running. (3) Confirmed by the user at the end of Phase 3: the UAC hosts path, the prompts with the clipboard choice, the menu, and the hidden-console fix for services. (4) Deliberate differences are listed under "Deliberate differences from Node" below. Phase 4 also found and fixed a bug Node doesn't have: `Handle::open_process` built its handle eagerly (`then_some`), so a failed `OpenProcess` closed a null handle and replaced `ERROR_ACCESS_DENIED` with `ERROR_INVALID_HANDLE`. A non-admin terminal therefore didn't see a MySQL running as a Windows service, and `pid_alive` called SYSTEM processes dead.
- [x] **Phase 5: GUI (`wsv-gui`, NSH).** NSH re-checked on 2026-11-22: v0.6.1 (released 2026-11-20), on crates.io, Win32/Direct2D backend, Rust tray and menu API, builds with plain `cargo`; usable, so no fallback was needed. NSH crates use `default-features = false` (no QuickJS, WebView2 or wgpu). NSH runs tokio inside the GUI only; the CLI's tree has none. Done: tray icon (status-colored dot drawn in code, tooltip, per-service toggles, start/stop all, open, quit; closing the window keeps the tray); dashboard with live status (1 s while shown, 5 s while only the tray is) and start/stop/restart; log viewer (`wsv_core::logs`: Nginx error/access, the PHP watchdog log, MySQL's `log-error` from `my.ini` or `*.err`); version install (download progress) and switch; site list/create/delete (inline confirmation; asks for the MySQL root password when none is configured); `nginx -t` button; single instance; `--hidden`. The core gained `wsv_core::internal`, the one place that builds and parses the `php-watchdog` and `hosts-helper` arguments, so `wsv-gui.exe` can run both (the core re-runs the current executable). Watchdog recognition now looks at `wsv.exe` and `wsv-gui.exe` command lines whichever binary runs. Measured (release, live stack): 41 MB private memory, ~1.9% of one core with the window shown, ~0.5% in the tray only; binary 10.7 MB; the GUI-started watchdog uses 2.9 MB private. Tested: 9 headless UI tests with a fake backend, real runs driven through UI Automation on the live stack (status, logs, versions, sites read-only, `nginx -t`, PHP restart with the GUI's watchdog respawning a killed worker) and in the sandbox (MySQL start/stop, PHP 8.4.28 ↔ 8.6.0, a real PHP 8.5.13 install with progress, site create and delete). The user checked the window, tray and Versions layout visually.
- [x] **Phase 6: Cutover.** Done 2026-11-22, each step confirmed by the user. The catalog moved to `catalog/stacks.json`. `wsv` and `wsv-gui` are installed with `cargo install --path crates/<crate> --locked --target-dir target` (reusing the workspace build) into `%USERPROFILE%\.cargo\bin`, plus a Start Menu shortcut `wsv` → `wsv-gui.exe` (no login item; the user chose not to). PHP was handed to the Rust watchdog for good (`wsv stack stop php` stopped Node's, `start php` started `wsv-php-watchdog.exe`). The global pnpm package was removed (`pnpm remove --global wsv`), and the Node code deleted (`index.js`, `src/`, `package.json`, `pnpm-lock.yaml`, `pnpm-workspace.yaml`, `tsconfig.json`, `types.ts`, `.prettierrc`, `node_modules`). `AGENTS.md` (Rust only; archive versions come from `Cargo.toml`), `README.md` (Rust only), `.env.example`, `.windsurfrules` (now points to `AGENTS.md`) and `scripts/bench.ps1` (no Node; `-Installed` compares with the global binary) updated. The core still recognizes and stops a leftover Node watchdog. The user checked the installed GUI from the Start menu.
- [ ] **Phase 7: Cross-platform + more services.** Split in two (the user's choice, 2026-11-22):
  - [x] **7a: Data-driven services + Redis and Mailpit (Windows).** Done 2026-11-22. `service/def.rs` holds one `ServiceDef` per service (ids, names, path/config env vars, default folders, process and marker executables, preserved items, ports, log files) and, for services without custom code, a `RunSpec` (argument template with `{listen}`/`{portN}`/`{install}`, folders to create, a config template, health check (`Listening`, `RedisPing`, `Http`), stop method (`Kill`, `RedisShutdown`), start timeout, web port). `service/generic.rs` runs any definition with a `RunSpec`; `service/probe.rs` has the loopback TCP probes. Nginx/PHP/MySQL keep their code but read the table (config paths, versions, install, logs, snapshot image names). Redis and Mailpit are **optional**: "all" for status/start/stop (CLI and GUI) means the core three plus installed optional services; `stack install` without a name installs only the core three; `stack list` shows all five. Catalog: Redis 8.10.3 (`redis-windows/redis-windows`, msys2 build, Apache-2.0; the maintained Windows port) and Mailpit 1.34.0 (`axllent/mailpit`), checksums matched to GitHub's digests and the release notes. Redis runs `redis-server redis.conf --bind 127.0.0.1 --port 6379 --protected-mode yes --daemonize no --logfile <abs>/logs/redis.log --dir <abs>/data` (absolute: Redis `chdir`s into `--dir` while parsing), stops with `SHUTDOWN` (saves `dump.rdb`), keeps `redis.conf` + `data/`. Mailpit runs `--smtp 127.0.0.1:1025 --listen 127.0.0.1:8025 --database data/mailpit.db --log-file logs/mailpit.log --disable-version-check`, keeps `data/`; `ServiceStatus.url` (JSON `url`) carries its web UI, the GUI card has an Open button. GUI: Redis/Mailpit cards and tray items appear once installed. Also: other-install warnings are grouped per executable (`describe_installs`), and a port held by such a process isn't repeated as "in use"; dashboard cards no longer keep blank space for empty rows.
  - [ ] **7b: Cross-platform.** Split further (the user's choice): **7b-1 Linux**, **7b-2 macOS**, then **7c GUI on GTK/AppKit**. Decisions: graviola TLS everywhere; per-user XDG paths on Unix (stacks `~/.local/share/wsv/<stack>`, config `~/.config/wsv/<stack>`, sites `~/www`); PHP runs as php-fpm on Unix (static-php-cli has no php-cgi), Windows keeps php-cgi + watchdog.
    - [x] **7b-1: Linux.** Done 2026-11-22. Catalog schema 2 (`builds` per `windows-x86_64`/`linux-x86_64`/`linux-aarch64`/`macos-*`, one archive or a list merged into one folder; stack-level `system.{linux,macos}` for "use the system install"); `install --system` (`install/system.rs`); tar.gz/tar.xz extraction (modes without setuid, safe relative symlinks); `platform/unix.rs` + `platform/linux.rs` (`/proc` processes and listeners, setsid spawning, sudo/pkexec, Secret Service keyring without tokio, port-80 `setcap` hint, `libaio.so.1t64` alias for MySQL); `service/php_fpm.rs`; Nginx always runs with its own `-p` prefix; processes of another user are foreign. Linux sources: PHP 8.5/8.4 static-php-cli bulk builds, MySQL 8.4 official tarballs, Mailpit official builds, Nginx and Redis from the package manager. The GUI is Windows-only until 7c. Verified in WSL Ubuntu 26.04 with a static musl build cross-compiled from Windows (no C toolchain): unit tests, install, start/stop/restart of all five services, MySQL on loopback, Redis SET/GET, `site create`/`delete` with hosts through sudo.
    - [x] **7b-2: macOS.** Done 2026-11-22. The user has no Mac, so `.github/workflows/macos.yml` verifies it on GitHub's `macos-15` (Apple silicon) and `macos-15-intel` runners: unit tests plus a real run (install, start with Nginx as root via `sudo -n`, WordPress site on `.local` with `::1`, restart, delete, stop); green. Its first run found that the macOS short process name holds 15 characters (fixed). `platform/macos.rs`: processes via `proc_listallpids` + `PROC_PIDT_SHORTBSDINFO` (any user's) + `proc_pidpath`, command lines via `KERN_PROCARGS2`, listeners via `PROC_PIDLISTFDS`/`PROC_PIDFDSOCKETINFO` (hand-written `socket_fdinfo` with compile-time layout asserts, size 792; no new crates), login-keychain store (`apple-native-keyring-store` 1.0.2, `keychain`), `pbcopy`, elevation through sudo or `osascript ... with administrator privileges`. Correction to the earlier note: since 10.14 only the **wildcard** address is free below 1024; `127.0.0.1:80` still needs root. The user's decisions: the Nginx master runs as root through sudo/the dialog (`-g "user <me> <group>;"`, log files pre-created as the user, `-t`/`-s` through sudo too, SIGKILL fallback through sudo), and sites get `127.0.0.1` **and** `::1` hosts entries plus `listen [::1]:80` (mDNS `.local` delay). Other users' sockets are invisible on macOS, so `process::listeners` adds loopback connect probes for service ports. Catalog: PHP 8.5.8/8.4.23 static-php bulk (`macos-*`), MySQL 8.4.13 `macos15-arm64` (MD5 matches Oracle's) and **8.4.11 for `macos-x86_64`** (Oracle's last Intel build; MD5 matches the archive), Mailpit 1.34.0 darwin (GitHub digests), `system.macos` Homebrew Nginx/Redis with a `{prefix}` placeholder for `/opt/homebrew` or `/usr/local`.
    - Original 7b scope: implement `platform/macos.rs` and `platform/linux.rs`. Pick a rustls crypto provider for macOS/Linux (`ureq` is built with `rustls-no-provider` there, so HTTPS downloads fail until then). Catalog schema v2 with releases per OS and processor type, plus an option to "use the system install". PHP for macOS/Linux from static-php-cli builds; MySQL from the official tarballs; Nginx from the package manager or a static build; Redis/Mailpit official Linux/macOS builds. `DefaultPaths` is now `tools`/`config`/`document_root` roots plus each definition's folder names (the `other.rs` stub gives `/opt/wsv`, `/opt/wsv/etc`; on Linux the MySQL config folder name `MySQL` may want lower case).
  - [ ] **7c: GUI on Linux/macOS. DEFERRED on purpose (the user's decision, 2026-11-22): the user only uses a Windows laptop now, so `wsv-gui` stays Windows-only. Don't start 7c unless the user asks for it.** `wsv-gui` is `cfg(target_os = "windows")` until then. Bring it up on NSH's GTK (Linux) and AppKit (macOS) backends, if NSH 0.6 has them (check the crate source); tray, autostart and the "open" helpers per OS; NSH's ureq/ring must build for those targets.
- [x] **Phase 8 (optional): `wsvd` supervisor.** Done 2026-11-27. Design chosen by the user: **clients act, wsvd keeps** (not "wsvd runs everything"): `wsv`/`wsv-gui` still start and stop services themselves (elevation, prompts and progress unchanged; services never depend on wsvd), then tell it what should run (`want`), and hold a service while working on it (`hold`, connection-scoped: start/stop/restart in `supervisor::control`, installs and `use` in `install::activate`), so it never restarts one under them; a hold waits for a restart of that service under way. wsvd (`wsv-core/src/supervisor/`: `daemon.rs`, `policy.rs`, `protocol.rs`) adopts what runs when it starts, checks the kept services every 2 s (every second with a subscriber), restarts one that is `Stopped` at once, then after 2/4/8/16 s, and gives up after 5 restarts in 10 minutes until it is started again; `restart_crashed` off = only report. Events go to `logs/wsvd.log` and to clients (last 50). Subscribers (the GUI) get every service's status plus the supervisor's info each tick (`ServiceStatus` now also deserializes); the GUI stops polling while pushed. Channel: JSON lines over a named pipe `\\.\pipe\wsv-wsvd-<sha256(data dir)[..8]>` (protected DACL for the user's SID, `FILE_FLAG_FIRST_PIPE_INSTANCE`, `PIPE_REJECT_REMOTE_CLIENTS`; clients open with `SECURITY_IDENTIFICATION`) or `<data dir>/wsvd.sock` (0600) on Unix; client calls time out (3 s, a hold 60 s) on a helper thread. It runs as the internal command `wsvd` from a copy `<data dir>/bin/wsvd[.exe]`. Startup is opt-in (the user's choice, as options on a new GUI **Settings** page): `settings.json` (`supervisor.auto_start`, `supervisor.restart_crashed`, `wsv-core/src/settings.rs`); with auto-start, `wsv stack start`, the GUI's Start buttons and opening the GUI start it. CLI: `wsv supervisor status|start|stop|restart|enable|disable|config`; `stack status` adds a line (and `supervisor` in JSON) while it runs. Verified on Windows (sandbox: crash restarts of Redis/Mailpit/PHP/Nginx, give-up, holds during restart, settings, auto-start, GUI push) and Linux (WSL).

## Deliberate differences from Node (Phase 4 sign-off)

| Area | Node | Rust | Why |
|---|---|---|---|
| Usage errors (unknown flag, bad service name, missing argument) | exit 1 (`wsv bogus` even exits 0) | exit 2, clap's message | Standard CLI convention; still non-zero |
| `stack status` with a service down | exit 0 | exit 3 | Plan requirement: scripts can test it |
| mysql client | `localhost`, console code page | `host=127.0.0.1`, `default-character-set=utf8mb4`, port from `my.ini` | Node waits ~2 s per call for `::1`, hashes non-ASCII passwords wrongly, ignores a non-3306 port |
| `wp-config.php` `DB_HOST` | always `localhost` | `127.0.0.1:<port>` when MySQL isn't on 3306 | Node's sites can't reach a MySQL on another port |
| MySQL upgrade backup | `data/` moved, backup can't be restored | `data/` and `my.ini` copied into the new install; the backup is a full pre-upgrade install | A real way back after an upgrade |
| `.env` location | `<repo>\.env` | `%LOCALAPPDATA%\wsv\.env` (or `WSV_ENV_FILE`) | The repo goes away at cutover |
| Extra overrides | none | `*_CONFIG_PATH`, `WSV_DATA_DIR`, `WSV_HOSTS_FILE`, `WSV_CREDENTIAL_TARGET`, `WSV_ENV_FILE` | Sandbox testing |
| `site info` times | local, `toLocaleString` | human: local `YYYY-MM-DD HH:MM:SS`; `--json`: ISO 8601 UTC | Stable JSON schema |
| Prompts without a terminal (`site delete` without `-y`, missing site name or password) | prompts anyway | fails with the flag to use | Never prompt without a terminal |
| PHP watchdog | `node php-watchdog.js` | `wsv-php-watchdog.exe` (a copy of `wsv.exe` in `%LOCALAPPDATA%\wsv\bin`) | No Node runtime |

**Transition caveat (resolved in Phase 6):** while both existed, Node did not know the Rust watchdog, so PHP had to be stopped by the tool that started it. Node is gone, and PHP runs under the Rust watchdog.

## Standing rules (carried over from the user's preferences)

- Always use PowerShell 7 (`pwsh`), never `powershell.exe`, both in commands and anywhere code shells out.
- Keep everything on its latest version: Nginx, PHP, MySQL 8 in the catalog, and all crates, including major updates.
- Security first: validate all input, use parameterized SQL, bind services to loopback only, use HTTPS plus checksum-verified downloads, never put secrets in arguments or logs, and request elevation only when needed.
