# WSV Project Rules for AI Agents

## Project Overview

**WSV (Web Server for Windows)** manages a local web stack (Nginx, PHP FastCGI, MySQL, plus the optional Redis, Valkey and Mailpit) on Windows 11, with a CLI (`wsv`) and a native desktop app (`wsv-gui`). Both are written in Rust on one shared core.

### Purpose
- Start, stop, restart and check the status of Nginx, PHP FastCGI, MySQL, Redis, Valkey and Mailpit
- Keep started services running (the optional supervisor, `wsvd`)
- Install, list and switch stack versions from a checksum-verified catalog
- Create and manage WordPress sites with their database, Nginx config and hosts entry
- One simple, fast interface for local web development on Windows

### Tech Stack
- **Language**: Rust (stable; `rust-toolchain.toml`), Cargo workspace
- **CLI**: `clap` 4 (derive) + `clap_complete`, `inquire` (prompts), `indicatif` (progress), `anstream`/`anstyle` (colors), `comfy-table`
- **GUI**: NSH 0.10 (native Win32/Direct2D)
- **Core**: `ureq` 3 (HTTP), `sha2`, `zip`, `serde`/`serde_json`, `keyring-core` + `windows-native-keyring-store`, `windows-sys` (Win32)

### Installed Commands

Users install the signed release into `%LOCALAPPDATA%\Programs\wsv` (`scripts/install.ps1`; on `PATH`, Start Menu shortcut `wsv`), and `wsv-gui` updates itself from the GitHub releases of `ultrafastwork/wsv` (Settings > Updates). The user's own laptop runs that release install too (since v0.2.0; the old `cargo install` copies were removed). To try changes, run the builds in `D:\cargo-target\wsv` or publish a release; the updater replaces only a folder that holds `.wsv-app`.

```pwsh
irm https://raw.githubusercontent.com/ultrafastwork/wsv/main/scripts/install.ps1 | iex   # install or repair the latest release
```

Ask the user before replacing their installed binaries: a running `wsv-gui` or PHP watchdog copy may hold them.

### Core Commands

```bash
wsv stack status [service]           # nginx|php|mysql|redis|valkey|mailpit; all if omitted (core + installed optional)
wsv stack start [service]            # Start services (all if omitted)
wsv stack stop [service]             # Stop services (all if omitted)
wsv stack restart <service>          # Restart a specific service (required)
wsv stack install [stack] [--version <ver>] [--force]  # Download + activate a catalog release (nginx, php, mysql if omitted)
wsv stack list [stack]               # Installed/available versions, * = active
wsv stack use <stack> [version]      # Activate an installed version (default if omitted)
wsv site list|info|create|delete     # Sites
wsv config mysql-password [--delete] # MySQL root password in Credential Manager
wsv config document-root [<folder>|--reset]   # where new sites go (DOCUMENT_ROOT in wsv's .env)
wsv supervisor status|start|stop|restart|enable|disable|config   # wsvd, keeps started services running
wsv stack outdated [stack]           # newer releases: in the catalog (installable) and upstream
wsv self-update [--check] [--yes]     # wsv itself: the newest signed release
wsv uninstall [--dry-run] [--yes]     # remove wsv itself; --remove-data|-mysql-password|-ca|-hosts for its leftovers
wsv completions <pwsh|bash|zsh|fish>
```

### External Dependencies (Pre-installed on System)
- Nginx at `C:/tools/nginx` (active version: `nginx-default`)
- PHP at `C:/tools/php` (active version: `php-default`)
- MySQL at `C:/tools/mysql` (active version: `mysql-default`)
- Configs in `C:/ProgramData/{nginx,php,MySQL}`, sites in `C:/www`

**Stack Version Convention:**
- `stack-default`: The active version used by the system
- `stack-blueprint`: Template configs copied during installation
- Specific versions: e.g., `php-8.3.29`, `nginx-1.29.4`

---

## Rust Workspace

The master plan is `.agents/plans/RUST_REWRITE_PLAN.md`; each session does the next unfinished phase.
The original Node.js implementation was removed at the Phase 6 cutover; git history before that commit has it if you need to check old behavior.

### Layout

```
Cargo.toml              # workspace, shared dependency versions, release profile
rust-toolchain.toml     # stable + rustfmt + clippy
catalog/stacks.json     # the stack catalog (releases, URLs, sha256), embedded into the binaries
assets/                 # wsv-logo.png, wsv.ico (from the logo), wsv-mark.png (the GUI sidebar's logo,
                        #   178x108, drawn 22 pt wide in a tile, a data: URI via wsv-gui's build.rs), resources.rs: the
                        #   build scripts' helper embedding the icon + version info into the exes (rc.exe)
crates/wsv-core/        # ALL logic (config, catalog, process, platform, service/, site/, install/, secrets,
                        #   settings.rs = settings.json, supervisor/ = wsvd: daemon, restart policy, protocol, client)
  src/platform/         # the ONLY OS-specific code (windows.rs, unix.rs + linux.rs/macos.rs; other.rs = stubs)
  src/service/          # Service trait, def.rs (THE service table), generic.rs (runs data-driven services:
                        #   Redis, Valkey, Mailpit), probe.rs, nginx.rs, php.rs, mysql.rs, watchdog.rs
crates/wsv-cli/         # binary `wsv`: clap + output formatting only
crates/wsv-gui/         # binary `wsv-gui`: NSH desktop app (backend.rs = the core behind a trait,
                        #   store.rs = state/jobs, pages/, ui/ = styled controls, tray.rs, tests/app.rs)
scripts/bench.ps1       # hyperfine benchmarks (pwsh)
scripts/update-catalog.ps1   # bump catalog/stacks.json to the upstreams' newest releases (sha256 published or computed)
scripts/release.ps1     # build, pack, sign (latest.json) and publish a GitHub release
scripts/install.ps1     # users: install the latest release into %LOCALAPPDATA%\Programs\wsv
scripts/uninstall.ps1   # users: remove wsv without wsv (a broken install); the same as `wsv uninstall`
LICENSE.md              # FSL-1.1-ALv2 (fair source; Apache 2.0 after two years)
```

### Commands

```pwsh
cargo build --release                      # binaries: D:\cargo-target\wsv\release\wsv.exe, wsv-gui.exe
cargo run -p wsv-cli -- stack status       # dev run
cargo run -p wsv-gui                       # the desktop app (first build of NSH takes minutes)
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo clippy --workspace --all-targets --target x86_64-unknown-linux-gnu -- -D warnings   # Linux check, no C toolchain needed
cargo clippy -p wsv-core -p wsv-cli --all-targets --target aarch64-apple-darwin -- -D warnings   # macOS check (also x86_64-apple-darwin); can't link here
# Linux binary/tests from Windows (static musl, runs in WSL or any distro; tests: add `test --no-run`, run the printed files in WSL):
cargo build --release -p wsv-cli --target x86_64-unknown-linux-musl --config 'target.x86_64-unknown-linux-musl.linker="rust-lld"'
pwsh scripts/bench.ps1                     # needs hyperfine (scoop install hyperfine); -Installed compares with the global wsv
```

### Rules

- **Build output lives on D:.** `.cargo/config.toml` (this machine only, ignored by git) sets `build.target-dir = "D:/cargo-target/wsv"` (C: is short on space), so there is no `target/` in the repo. The folder is wsv's own: `cargo clean` here doesn't touch other projects, which have theirs beside it. A new clone or worktree lacks that file and falls back to the shared `D:/cargo-target` from `%USERPROFILE%\.cargo\config.toml`: give it its own folder (e.g. `D:/cargo-target/wsv-<name>`) and never run `cargo clean` before that. Ask cargo for it (`cargo metadata --format-version 1 --no-deps`, `target_directory`) instead of hardcoding `target\`. `cargo install --path` ignores that setting (it builds in a temp folder on C:), so always pass `--target-dir D:/cargo-target/wsv`. rust-analyzer builds into its own subfolder (VS Code `rust-analyzer.cargo.targetDir: true`), so it no longer locks the DLLs cargo needs. Keep the dev build between sessions (NSH rebuilds take minutes); clean it only when space is low (see **Disk Cleanup** below). The paging file is on D: as well (C: fixed at 2 GB, D: 16–32 GB; set 2026-11-22), but Windows has skipped D: at boot: if `Get-CimInstance Win32_PageFileUsage` lacks D: and builds fail with out-of-memory errors, ask the user before adding it live (elevated `NtCreatePagingFile`) or stopping rust-analyzer. Use `-j 4` when memory is tight.
- **Cross-platform:** the CLI and core build for Windows, Linux (Phase 7b-1) and macOS (7b-2). `wsv-gui` is Windows-only (`cfg(target_os = "windows")`) **on purpose**: the GUI for Linux/macOS (Phase 7c) is deferred because the user only uses a Windows laptop now; don't start it unless asked. Unix paths are per-user XDG; PHP runs as php-fpm on Unix. Test Linux in WSL with the musl build; the WSL user's distro nginx/redis are disabled for that. macOS can only be compile-checked here; the user tests on a Mac. On macOS the Nginx master runs as root through `platform::root_command` (only root may listen on 127.0.0.1:80), sites also get `::1` hosts entries, and other users' sockets are invisible (`process::listeners` probes service ports instead).
- **Quality gates before calling anything done:** fmt check, clippy `-D warnings`, tests, real command runs, benchmarks.
- **No `tokio` or other async runtime in the CLI path.** Parallel work uses `std::thread::scope`. (NSH runs tokio inside `wsv-gui` only; `cargo tree -p wsv-cli -i tokio` must stay empty.)
- **GUI window model (NSH ≥ 0.7):** the root (`App`) is an invisible app host: the store, poll and tray live there; the UI lives in `window().id("main")…content(shell)` (`lib.rs::main_window`). `current_window()`/`title_bar()` work only inside that content. Quit mode is `Explicit` (the app lives in the tray), closing hides the window, and a second launch (`on_reopen`) and the tray call `MainWindow::show`. `--hidden` starts with the window not opened yet.
- **GUI (`wsv-gui`, NSH 0.10):** NSH crates with `default-features = false` (the defaults add QuickJS, WebView2, wgpu, editors). It calls only `wsv-core`, through `backend::Backend`; blocking core calls run in `blocking(..)`, and the store's tasks run under the root's owner so a job outlives the button that started it. Look APIs up in the NSH crate source, never by analogy. Test the UI headless with a fake backend (`crates/wsv-gui/tests/app.rs`); drive the real window through Windows UI Automation (test ids are AutomationIds). Image only the wsv window itself (`PrintWindow`), never the screen.
- **Design consistency is very important** (the user's rule): every screen of `wsv-gui` must look like part of the same app. Before you design or change one, look at the others and reuse their parts: `ui::panel` cards, `size::*` widths and spacing, type sizes, buttons, pills, switches. Put a new look in `ui/` and apply it everywhere, or don't add it. No cards of uneven height side by side with holes between them, and few horizontal lines.
- **Internal commands** (`php-watchdog`, `hosts-helper`, `wsvd`): the core re-runs the current executable, which may be `wsv` or `wsv-gui`. Both call `wsv_core::internal::dispatch()` first in `main`; build and parse their arguments only in `wsv_core::internal`.
- **Supervisor (wsvd):** clients act, wsvd keeps. Anything that starts, stops or restarts a service goes through `supervisor::control` (hold + want); anything else that takes a service down for a while (installs, `use`) holds it with `supervisor::hold`. Without a running wsvd both are no-ops. Test it with the sandbox's data folder (its own pipe); stop a sandbox wsvd at the end (`wsv supervisor stop` with the sandbox environment).
- **Crates:** before adding a crate, check it had a release in the last ~6 months and use its newest version (majors included). Declare versions in `[workspace.dependencies]`.
- **OS code only in `wsv-core/src/platform/`.** Use `platform::exe_name("nginx")`, never a literal `"nginx.exe"`.
- **Never let a background service inherit wsv's handles.** Spawn long-running processes only via `platform::spawn_background` (no console, its own process group, breaks away from the terminal's job, std handles not inherited). Short-lived tools use `platform::hide_window`.
- **Errors:** return `wsv_core::Error` with `.hint("exact fix command")`. The CLI prints `fix:` lines; `--json` carries both fields.
- **Output:** `--json` on every command (stable schema), `-v` adds detail, `-q` prints nothing except errors. Results go to stdout; progress and warnings go to stderr.
- **Secrets never in child process arguments.** MySQL uses a temp option file plus stdin.
- **Services are data:** everything about a service (names, env vars, folders, executables, ports, preserved files, logs) lives in its `ServiceDef` in `wsv-core/src/service/def.rs`. A simple service needs only a definition with a `RunSpec` (args template, health check, stop method, config template) plus a catalog entry; Nginx, PHP and MySQL keep custom code. Redis, Valkey and Mailpit are optional (`core: false`): "all" means the core services plus installed optional ones. Valkey is Redis's drop-in fork on the same port; Redis has `yields_to: Valkey`, so starting "all" (`service::startable`, CLI and GUI) skips Redis when Valkey is installed too.
- **Sites are records:** a site is what has a record in `<data dir>/sites/` (or, from before the records, wsv's own Nginx config serving that folder: `site::older_site`). Every other folder in the document root is the user's: never list, change or delete it.
- **Catalog:** versions, URLs and checksums live in `catalog/stacks.json` (HTTPS only, sha256 = 64 lowercase hex). It is embedded at compile time, so a catalog change needs a rebuild and a release. It is the trust anchor: nothing is installed that it doesn't list with its SHA-256, and nothing installs by itself (newer releases are shown; the user clicks Install or runs `wsv stack install`).
- **MySQL's release lines:** a switch to a newer line (8.4 to 9.7) can't be undone in place, so `install::upgrade_warning` describes it and `Reporter::confirm_upgrade` must agree (default: no; the CLI asks or takes `--yes`, the app's Versions card asks first). A downgrade is refused. "The version to install" is the catalog's default, never its newest.
- **Keeping stacks current:** each stack's `upstream` sources in the catalog (an HTTPS page and a `prefix{version}suffix` pattern; optional `os`, `branches`, `branch_parts`) feed `wsv stack outdated` and the Stack page's Versions card (`wsv-core/src/upstream.rs`). To bump the catalog, run `pwsh scripts/update-catalog.ps1` (`-DryRun` first; `-Stack a,b` to limit it; `-Add stack=version` for a new branch such as a MySQL LTS line). It takes the SHA-256 that upstream publishes (PHP's `releases.json`, GitHub asset digests), otherwise it downloads and hashes the build, and it saves after each bump. Policy: the newest patch of every listed branch, PHP 8.2+ on Windows, MySQL LTS lines only (8.4 the default, and 9.7), Nginx mainline, Redis/Valkey/Mailpit newest. Test new versions in the sandbox, then release.
- **Releases and the updater:** bump `version` in `[workspace.package]` and commit, then run `pwsh scripts/release.ps1` (`-NoPublish` to try it first). It builds and packs `wsv-<ver>-windows-x86_64.zip` (`wsv\` plus `.wsv-app`), writes and signs `latest.json` (`nsh update-manifest`, Ed25519), verifies it against the app's own key, and publishes GitHub release `v<ver>` on `ultrafastwork/wsv`. The secret key lives only in `%USERPROFILE%\.wsv-release\wsv.secret` (or `$env:WSV_RELEASE_KEY`): never commit it, print it or pass it as an argument. Its public half is `assets/release-key.pub`, embedded in both programs. Checking, verifying (Ed25519 through graviola, SHA-256) and installing live in `wsv-core/src/update.rs`, shared by the app and `wsv self-update`; `nsh-updater` is not used, and never add it to the CLI. The app downloads a newer version to `<data dir>/updates` in the background (`update::prepare`); it is verified again right before it installs, which is always the user's click. To test an update for real, build a throwaway copy with a lower version and let it take the published release. An update swaps the whole install folder (a running `wsv.exe` is renamed aside) and restarts the app, which restarts an outdated wsvd at launch.
- **Uninstalling** (`wsv-core/src/uninstall.rs`, `platform/windows_install.rs`): `scripts/uninstall.ps1` does the same without wsv, and `scripts/install.ps1` writes the "Installed apps" entry that `refresh_installed_app` keeps right after an update: change them together. A new file in the data folder goes in `DATA_ENTRIES` and in the script's list. Never test it on the user's install: use a throwaway copy with `LOCALAPPDATA`, `WSV_REGISTRY_ROOT` (a key under HKCU used in its place), `WSV_START_MENU`, `WSV_DATA_DIR`, `WSV_HOSTS_FILE` and `WSV_CREDENTIAL_TARGET` set. `WSV_GUI_APP_ID` lets a test copy of the app run beside the user's.
- **Repositories:** `origin` is `ultrafastwork/wsv` (public, history since v0.2.0). `archive` is the private `contactjavas/wsv` with the full earlier history (local branch `archive/main`). Push to `origin` only.
- **Crate pins:** `ureq` stays on the `~3.5` that `nsh-core` requires (one ureq in the tree); move it when NSH does.
- **Live stack:** the user works with it every day. Only read-only commands (`status`, `list`, `info`, `outdated`) may run against `C:/tools/*` without asking. Ask the user before every start, stop or restart of a live service, also when a sandbox test needs a port that a live service holds (Nginx, PHP, Redis, Valkey and Mailpit use the same ports in the sandbox; MySQL has its own, 3307). In the sandbox no question is needed: start, stop and restart its services freely. Test start/stop/restart, install, use, site create and site delete in `C:\tools\wsv-sandbox\` with `NGINX_PATH`/`PHP_PATH`/`MYSQL_PATH`/`REDIS_PATH`/`VALKEY_PATH`/`MAILPIT_PATH`/`*_CONFIG_PATH`/`DOCUMENT_ROOT`/`WSV_DATA_DIR` overrides (`C:\tools\wsv-sandbox\sandbox-env.ps1` sets them). Leave services in the state you found them. Stop PHP with the same build that started it if you test with `D:\cargo-target\wsv\release\wsv.exe` while the global `wsv` runs the watchdog.
- Always use PowerShell 7 (`pwsh`), never Windows PowerShell (`powershell.exe`), in commands and anywhere code shells out.

## Security

- Security is a **critical priority** in all implementations
- Never hardcode sensitive data (passwords, API keys, tokens)
- Validate all user inputs
- Use parameterized queries for database operations
- Bind services to loopback only; HTTPS plus checksum-verified downloads
- Follow principle of least privilege; request elevation only when needed

## Development Workflow

### 1. Implementation

- Write clean, maintainable code
- Follow existing code patterns in the project

### 2. Verification

- **Always verify** your implementation works correctly
- Test the implementation after making changes
- Use automated flags (`--yes`, `-y`) to reduce manual confirmation prompts

### 3. Testing Loop

```
1. Implement changes
2. Test the implementation
3. Examine results
4. If incorrect → fix → test again → examine again
5. Repeat until correct
```

## Documentation Updates

### After Completing Tasks

Agent files live in `.agents/` (tracked): `plans/`, `prompts/`, `tasks/`, `analysis/`, `skills/`. Screenshots go to `.agents/screenshots/` (git-ignored: per session, kept locally only). Git history is the archive: no versioned copies.

1. **Update the Progress Handoff**
   - File: `.agents/tasks/PROGRESS_HANDOFF.md`
   - Replace the previous session's content with this session's: decisions, what was done, what was verified, what is still to do, notes
   - Earlier sessions: `git log -p -- .agents/tasks/PROGRESS_HANDOFF.md`

2. **Update the Agent Prompt**
   - File: `.agents/prompts/AGENT_PROMPT.md`
   - Write the user's instructions for the next session
   - If no instructions provided, write: "Waiting for user's instruction."

3. **Update README.md**
   - Update user-facing documentation when necessary
   - Keep it current with new features/changes

## Disk Cleanup

**Keep the dev build** (`D:\cargo-target\wsv\debug`) at the end of a session: the next one reuses it instead of rebuilding NSH for minutes. Run `cargo clean --profile dev` only when D: has less than 40 GB free or `D:\cargo-target\wsv` is over 30 GB. Clean only wsv's folder, never `D:\cargo-target` itself or another project's.

At the end of every session, after the quality gates pass and before committing, remove what else the session left behind (keep `release/`: it holds the built `wsv.exe`/`wsv-gui.exe`):

```pwsh
# cross-target and scratch output: only the folders this session created
Remove-Item D:/cargo-target/wsv/x86_64-unknown-linux-musl, D:/cargo-target/wsv/x86_64-unknown-linux-gnu, D:/cargo-target/wsv/aarch64-apple-darwin, D:/cargo-target/wsv/x86_64-apple-darwin, D:/cargo-target/wsv/x86_64-pc-windows-msvc, D:/cargo-target/wsv/dist, D:/cargo-target/wsv/tmp -Recurse -Force -ErrorAction SilentlyContinue
```

- Delete temp files and folders you made (scripts, downloads, extracted zips, screenshots) in `%TEMP%` or the scratchpad.
- In `C:\tools\*` and `C:\tools\wsv-sandbox\*`, delete `*.bak-*` folders that a successful install or `use` left behind, and sandbox versions installed only for a test.
- Report the freed space (`Get-PSDrive C,D`) in the progress handoff.

## Git Workflow

### After All Tasks Complete

1. **Stage changes**: `git add .`

2. **Commit with proper format**:
   - **Subject line**: < 50 characters, imperative mood
   - **Description**: Detailed explanation (can be longer)
   
   ```bash
   git commit -m "type: brief subject" -m "Detailed description here.
   
   - Change 1
   - Change 2
   - Change 3"
   ```
   
   **Commit types**:
   - `feat:` - New feature
   - `fix:` - Bug fix
   - `refactor:` - Code refactoring
   - `docs:` - Documentation changes
   - `chore:` - Maintenance tasks

3. **Push to GitHub**: `git push`

### Available Tools

- Git MCP server
- GitHub MCP server
- Terminal with `gh` command (github-cli is globally installed)

## Session Handoff

After pushing changes to GitHub, provide a copyable prompt for the next AI agent session:

```
Please execute the instructions in:
.agents/prompts/AGENT_PROMPT.md
```

## Project Structure

```
wsv/
├── .agents/
│   ├── analysis/             # Design reviews, research, mockups
│   ├── plans/                # RUST_REWRITE_PLAN.md
│   ├── prompts/              # AGENT_PROMPT.md: the next session's instructions
│   ├── tasks/                # PROGRESS_HANDOFF.md: the last session
│   ├── skills/
│   └── screenshots/          # git-ignored
├── catalog/stacks.json       # Stack catalog
├── crates/                   # wsv-core, wsv-cli, wsv-gui
├── scripts/bench.ps1         # Benchmarks
├── Cargo.toml, Cargo.lock, rust-toolchain.toml
├── .env.example              # Copy to %LOCALAPPDATA%\wsv\.env
└── README.md
```
