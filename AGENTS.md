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
- **GUI**: NSH 0.10 (native Win32/Direct2D), `nsh-updater` for self-update
- **Core**: `ureq` 3 (HTTP), `sha2`, `zip`, `serde`/`serde_json`, `keyring-core` + `windows-native-keyring-store`, `windows-sys` (Win32)

### Installed Commands

Users install the signed release into `%LOCALAPPDATA%\Programs\wsv` (`scripts/install.ps1`; on `PATH`, Start Menu shortcut `wsv`), and `wsv-gui` updates itself from the GitHub releases of `ultrafastwork/wsv` (Settings > Updates). The user's own laptop runs that release install too (since v0.2.0; the old `cargo install` copies were removed). To try changes, run the builds in `D:\cargo-target` or publish a release; the updater replaces only a folder that holds `.wsv-app`.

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

The master plan is `ai-docs/plans/RUST_REWRITE_PLAN.md`; each session does the next unfinished phase.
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
LICENSE.md              # FSL-1.1-ALv2 (fair source; Apache 2.0 after two years)
```

### Commands

```pwsh
cargo build --release                      # binaries: D:\cargo-target\release\wsv.exe, wsv-gui.exe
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

- **Build output lives on D:.** `%USERPROFILE%\.cargo\config.toml` sets `build.target-dir = "D:/cargo-target"` (C: is short on space), shared by all Rust projects, so there is no `target/` in the repo. Ask cargo for it (`cargo metadata --format-version 1 --no-deps`, `target_directory`) instead of hardcoding `target\`. `cargo install --path` ignores that setting (it builds in a temp folder on C:), so always pass `--target-dir D:/cargo-target`. rust-analyzer builds into its own subfolder (VS Code `rust-analyzer.cargo.targetDir: true`), so it no longer locks the DLLs cargo needs. Clean up at the end of every session (see **Disk Cleanup** below), not after every build (NSH rebuilds take minutes). The paging file is on D: as well (C: fixed at 2 GB, D: 16–32 GB; set 2026-11-22), but Windows has skipped D: at boot: if `Get-CimInstance Win32_PageFileUsage` lacks D: and builds fail with out-of-memory errors, ask the user before adding it live (elevated `NtCreatePagingFile`) or stopping rust-analyzer. Use `-j 4` when memory is tight.
- **Cross-platform:** the CLI and core build for Windows, Linux (Phase 7b-1) and macOS (7b-2). `wsv-gui` is Windows-only (`cfg(target_os = "windows")`) **on purpose**: the GUI for Linux/macOS (Phase 7c) is deferred because the user only uses a Windows laptop now; don't start it unless asked. Unix paths are per-user XDG; PHP runs as php-fpm on Unix. Test Linux in WSL with the musl build; the WSL user's distro nginx/redis are disabled for that. macOS can only be compile-checked here; the user tests on a Mac. On macOS the Nginx master runs as root through `platform::root_command` (only root may listen on 127.0.0.1:80), sites also get `::1` hosts entries, and other users' sockets are invisible (`process::listeners` probes service ports instead).
- **Quality gates before calling anything done:** fmt check, clippy `-D warnings`, tests, real command runs, benchmarks.
- **No `tokio` or other async runtime in the CLI path.** Parallel work uses `std::thread::scope`. (NSH runs tokio inside `wsv-gui` only; `cargo tree -p wsv-cli -i tokio` must stay empty.)
- **GUI window model (NSH ≥ 0.7):** the root (`App`) is an invisible app host: the store, poll and tray live there; the UI lives in `window().id("main")…content(shell)` (`lib.rs::main_window`). `current_window()`/`title_bar()` work only inside that content. Quit mode is `Explicit` (the app lives in the tray), closing hides the window, and a second launch (`on_reopen`) and the tray call `MainWindow::show`. `--hidden` starts with the window not opened yet.
- **GUI (`wsv-gui`, NSH 0.10):** NSH crates with `default-features = false` (the defaults add QuickJS, WebView2, wgpu, editors). It calls only `wsv-core`, through `backend::Backend`; blocking core calls run in `blocking(..)`, and the store's tasks run under the root's owner so a job outlives the button that started it. Look APIs up in the NSH crate source, never by analogy. Test the UI headless with a fake backend (`crates/wsv-gui/tests/app.rs`); drive the real window through Windows UI Automation (test ids are AutomationIds). Image only the wsv window itself (`PrintWindow`), never the screen.
- **Internal commands** (`php-watchdog`, `hosts-helper`, `wsvd`): the core re-runs the current executable, which may be `wsv` or `wsv-gui`. Both call `wsv_core::internal::dispatch()` first in `main`; build and parse their arguments only in `wsv_core::internal`.
- **Supervisor (wsvd):** clients act, wsvd keeps. Anything that starts, stops or restarts a service goes through `supervisor::control` (hold + want); anything else that takes a service down for a while (installs, `use`) holds it with `supervisor::hold`. Without a running wsvd both are no-ops. Test it with the sandbox's data folder (its own pipe); stop a sandbox wsvd at the end (`wsv supervisor stop` with the sandbox environment).
- **Crates:** before adding a crate, check it had a release in the last ~6 months and use its newest version (majors included). Declare versions in `[workspace.dependencies]`.
- **OS code only in `wsv-core/src/platform/`.** Use `platform::exe_name("nginx")`, never a literal `"nginx.exe"`.
- **Never let a background service inherit wsv's handles.** Spawn long-running processes only via `platform::spawn_background` (no console, its own process group, breaks away from the terminal's job, std handles not inherited). Short-lived tools use `platform::hide_window`.
- **Errors:** return `wsv_core::Error` with `.hint("exact fix command")`. The CLI prints `fix:` lines; `--json` carries both fields.
- **Output:** `--json` on every command (stable schema), `-v` adds detail, `-q` prints nothing except errors. Results go to stdout; progress and warnings go to stderr.
- **Secrets never in child process arguments.** MySQL uses a temp option file plus stdin.
- **Services are data:** everything about a service (names, env vars, folders, executables, ports, preserved files, logs) lives in its `ServiceDef` in `wsv-core/src/service/def.rs`. A simple service needs only a definition with a `RunSpec` (args template, health check, stop method, config template) plus a catalog entry; Nginx, PHP and MySQL keep custom code. Redis, Valkey and Mailpit are optional (`core: false`): "all" means the core services plus installed optional ones. Valkey is Redis's drop-in fork on the same port; Redis has `yields_to: Valkey`, so starting "all" (`service::startable`, CLI and GUI) skips Redis when Valkey is installed too.
- **Catalog:** versions, URLs and checksums live in `catalog/stacks.json` (HTTPS only, sha256 = 64 lowercase hex). It is embedded at compile time, so a catalog change needs a rebuild and a release. It is the trust anchor: nothing is installed that it doesn't list with its SHA-256, and nothing installs by itself (newer releases are shown; the user clicks Install or runs `wsv stack install`).
- **Keeping stacks current:** each stack's `upstream` sources in the catalog (an HTTPS page and a `prefix{version}suffix` pattern; optional `os`, `branches`, `branch_parts`) feed `wsv stack outdated` and the Stack page's Versions card (`wsv-core/src/upstream.rs`). To bump the catalog, run `pwsh scripts/update-catalog.ps1` (`-DryRun` first; `-Stack a,b` to limit it; `-Add stack=version` for a new branch such as a MySQL LTS line). It takes the SHA-256 that upstream publishes (PHP's `releases.json`, GitHub asset digests), otherwise it downloads and hashes the build, and it saves after each bump. Policy: the newest patch of every listed branch, PHP 8.2+ on Windows, MySQL LTS lines only (8.4 the default; 9.7 to add), Nginx mainline, Redis/Valkey/Mailpit newest. Test new versions in the sandbox, then release.
- **Releases and the updater:** bump `version` in `[workspace.package]` and commit, then run `pwsh scripts/release.ps1` (`-NoPublish` to try it first). It builds and packs `wsv-<ver>-windows-x86_64.zip` (`wsv\` plus `.wsv-app`), writes and signs `latest.json` (`nsh update-manifest`, Ed25519), verifies it against the app's own key, and publishes GitHub release `v<ver>` on `ultrafastwork/wsv`. The secret key lives only in `%USERPROFILE%\.wsv-release\wsv.secret` (or `$env:WSV_RELEASE_KEY`): never commit it, print it or pass it as an argument. Its public half is `assets/release-key.pub`, embedded in `wsv-gui`. `nsh-updater` is in `wsv-gui` only (`src/update.rs`), never in the CLI. An update swaps the whole install folder (a running `wsv.exe` is renamed aside) and restarts the app, which restarts an outdated wsvd at launch.
- **Repositories:** `origin` is `ultrafastwork/wsv` (public, history since v0.2.0). `archive` is the private `contactjavas/wsv` with the full earlier history (local branch `archive/main`). Push to `origin` only.
- **Crate pins:** `ureq` stays on the `~3.5` that `nsh-core` requires (one ureq in the tree); move it when NSH does.
- **Live stack:** read-only commands and start/stop/restart may run against `C:/tools/*`. Test install, use, site create and site delete in `C:\tools\wsv-sandbox\` with `NGINX_PATH`/`PHP_PATH`/`MYSQL_PATH`/`REDIS_PATH`/`VALKEY_PATH`/`MAILPIT_PATH`/`*_CONFIG_PATH`/`DOCUMENT_ROOT`/`WSV_DATA_DIR` overrides (`C:\tools\wsv-sandbox\sandbox-env.ps1` sets them). Leave services in the state you found them. Stop PHP with the same build that started it if you test with `D:\cargo-target\release\wsv.exe` while the global `wsv` runs the watchdog.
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

Follow this **3-step process** for progress handoff and agent prompt:

#### Step 1: UPDATE (Current Session)

1. **Update Progress Handoff**
   - File: `ai-docs/progress-handoffs/PROGRESS_HANDOFF.md`
   - Document what was completed in the current session
   - Include: tasks completed, files modified, current state

2. **Update Agent Prompt**
   - File: `ai-docs/prompts/AGENT_PROMPT.md`
   - Update based on user's instructions for next session
   - If no instructions provided, write: "Waiting for user's instruction."

#### Step 2: ARCHIVE (Preserve Current Session)

After updating, copy both files to archived versions:

- **Naming format**: `{filename}_v{version}+{incremental}.md`
- **Version**: Taken from `version` under `[workspace.package]` in the root `Cargo.toml` (e.g., `0.1.0`)
- **Incremental**: +1 from the previous archive number

**Examples**:
- `PROGRESS_HANDOFF.md` → `PROGRESS_HANDOFF_v0.1.0+1.md`
- `AGENT_PROMPT.md` → `AGENT_PROMPT_v0.1.0+1.md`
- Next archive: `PROGRESS_HANDOFF_v0.1.0+2.md`, etc.

#### Step 3: RENEW (Prepare for Next Session)

After archiving, **reset the main files** for the next AI agent session:

1. **Renew Progress Handoff** (`PROGRESS_HANDOFF.md`)
   - Clear previous session content
   - Prepare fresh template for next session

2. **Renew Agent Prompt** (`AGENT_PROMPT.md`)
   - Write user's instructions for the next AI agent
   - If no instructions provided: "Waiting for user's instruction."

---

3. **Update README.md**
   - Update user-facing documentation when necessary
   - Keep it current with new features/changes

## Disk Cleanup

Both drives fill up fast. At the end of every session, after the quality gates pass and before committing, remove what the session left behind (keep `release/`: it holds the built `wsv.exe`/`wsv-gui.exe`):

```pwsh
cargo clean --profile dev                  # D:\cargo-target\debug (~10 GB after GUI work)
# cross-target and scratch output: only the folders this session created
Remove-Item D:/cargo-target/x86_64-unknown-linux-musl, D:/cargo-target/x86_64-unknown-linux-gnu, D:/cargo-target/aarch64-apple-darwin, D:/cargo-target/x86_64-apple-darwin, D:/cargo-target/x86_64-pc-windows-msvc, D:/cargo-target/dist, D:/cargo-target/tmp -Recurse -Force -ErrorAction SilentlyContinue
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
ai-docs/prompts/AGENT_PROMPT.md
```

## Project Structure

```
wsv/
├── ai-docs/
│   ├── plans/                # RUST_REWRITE_PLAN.md
│   ├── progress-handoffs/    # Session progress tracking
│   │   └── PROGRESS_HANDOFF.md
│   └── prompts/              # Agent instructions
│       └── AGENT_PROMPT.md
├── catalog/stacks.json       # Stack catalog
├── crates/                   # wsv-core, wsv-cli, wsv-gui
├── scripts/bench.ps1         # Benchmarks
├── Cargo.toml, Cargo.lock, rust-toolchain.toml
├── .env.example              # Copy to %LOCALAPPDATA%\wsv\.env
└── README.md
```
