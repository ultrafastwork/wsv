# Progress Handoff

## Previous Session: Rust rewrite, Phase 5 (2026-11-22)

### Summary

Phase 5 (the desktop GUI) of `ai-docs/plans/RUST_REWRITE_PLAN.md` is done and ticked. `wsv-gui` is a native Windows app built with NSH 0.6.1 on `wsv-core` only: dashboard with live status and start/stop/restart, Nginx config test, log viewer, version install/switch with progress, site list/create/delete, and a tray icon with per-service toggles. It was tested headless (fake backend), on the live stack and in the sandbox (driven through Windows UI Automation), and checked visually by the user. All quality gates pass and the CLI got slightly faster.

### NSH check (before any code)

NSH v0.6.1 was released 2026-11-20 and is on crates.io (`nsh-core`, `nsh-base`, `nsh-platform-windows`). It has a Win32/Direct2D backend, Rust tray and menu APIs, and builds with plain `cargo` (the `nsh` CLI and the `huacnlee/cargo` fork are optional). It is usable, so FerroUI was not needed. A spike window ran at ~46 MB private memory with 0 ms idle CPU. The NSH crates are used with `default-features = false`, so QuickJS, WebView2, wgpu, the editors and SVG are not built in. NSH runs tokio inside the GUI; `cargo tree -p wsv-cli -i tokio` finds nothing.

### What changed

- **`wsv-core`**
  - `internal.rs` (new): builds and parses the arguments of the two internal commands the core re-runs the current executable for (`php-watchdog`, `hosts-helper`), plus `dispatch()`. Both `wsv` and `wsv-gui` call it first in `main`. Before this, a GUI-started PHP would have launched `wsv-gui.exe php-watchdog …`, which nothing parsed. `php.rs` and `hosts.rs` build their arguments here; round-trip tests.
  - `logs.rs` (new): each service's log files (Nginx `logs/error.log` and `access.log`; the PHP watchdog log; MySQL `log-error`/`log_error` from `my.ini`, relative to the datadir, else `*.err` in the datadir) and `tail()` (reads at most N bytes from the end, drops a partial first line, keeps the last N lines, lossy UTF-8).
  - `process.rs`: watchdog recognition reads the command lines of `wsv.exe`, `wsv-gui.exe`, `wsv-php-watchdog.exe` and `node.exe` whichever binary runs (a GUI-started watchdog falls back to `wsv-gui.exe` itself if its copy is locked). New `GUI_EXE`.
  - `watchdog.rs`: `WatchdogArgs` derives `PartialEq`.
- **`wsv-cli`**: the clap `PhpWatchdog`/`HostsHelper` variants are gone; `main` calls `wsv_core::internal::dispatch()` first. Same command lines as before.
- **`wsv-gui`** (new; library + binary)
  - `backend.rs`: `Backend` trait (status, act, `nginx -t`, logs, versions, install, use, sites, create/delete site) and `Core`, its `wsv-core` implementation (catalog parsed on first use). `JobReporter` implements `Reporter` into a shared `Progress` the UI reads every 150 ms.
  - `store.rs`: signals for page, services, job, notices; `refresh()` (no overlapping polls); `run_job()` (one job at a time, worker thread through `blocking`, notice with result and `fix:` hint); open file, show in folder, open link. Backends are registered by key, because a root's props must be plain values (`JsValue`). **Important:** tasks and timers run under the root's owner. Otherwise a job started from a button that then disappears (the create form, the delete confirmation) was cancelled with it, and the job bar stayed forever. A headless test found this.
  - `model.rs`: view models with `PartialEq` (an unchanged poll wakes nothing) and formatting, unit-tested.
  - `pages/`: dashboard, logs (tail every 1 s while open, follow), versions (fixed 48 pt rows, action column), sites (create form, inline delete confirmation, root-password card). `ui/`: palette and styled controls (button, field, `nsh_base::checkbox`, card, badge). `shell.rs`: sidebar, job bar with progress, notices. `tray.rs`: RGBA dot icon by overall state, tooltip, menu.
  - `lib.rs`: root `App` (close hides to tray; poll every 1 s while shown, every 5 s while hidden or minimized). `main.rs`: internal dispatch, `--hidden`, single instance, window 960×680 (min 720×480), restores its last position.
  - `tests/app.rs`: 9 headless tests on the real NSH engine with a fake backend (dashboard status and start, stop-all order, error with `fix:`, `nginx -t`, install/activate, logs, create with a session password, missing admin password, delete with confirmation).
- **Workspace**: NSH workspace dependencies; `[profile.dev.package."*"] debug = false`. NSH's debug info had filled the disk: `target\debug` was 8.3 GB with 1.2 GB free on C:. It's 2.1 GB after `cargo clean --profile dev`.
- **Docs**: plan (Phase 5 ticked, layout), `AGENTS.md` (GUI layout, `cargo run -p wsv-gui`, GUI rules, internal commands), `README.md` (desktop app section, watchdog note, new benchmark numbers).

### Verified

- **Gates:** `cargo fmt --check`, `clippy --workspace --all-targets -D warnings`, `cargo test --workspace` (114: core 90, CLI 6, GUI 9 unit + 9 headless), Linux `cargo check --workspace`: all pass.
- **Live stack** (GUI driven through UI Automation; the test ids are AutomationIds): dashboard values match `wsv stack status`; `nginx -t` shows valid; **Restart PHP from the GUI**: 0.9 s, watchdog = `wsv-php-watchdog.exe` copied from `wsv-gui.exe` (same size), Node's watchdog stopped; a killed worker respawned in 2 s. Logs show Nginx `error.log` and MySQL `mysql-error.log` (from `my.ini`). Versions and Sites match `wsv stack list`/`site list`. Single instance: a second launch brings the hidden window back and exits 0. PHP handed back (Rust stop, `node index.js stack start php`). End state = start state: all running, PHP under the Node watchdog.
- **Sandbox** (GUI with `sandbox-env.ps1`): MySQL started/stopped on 3307; PHP 8.4.28 → 8.6.0 → 8.4.28; **PHP 8.5.13 installed** (progress 65→100%, extract, activate, opcache note), then back to 8.4.28; site `guitest` created (installer off, hosts entry in the sandbox hosts file), checked with `wsv site info`, deleted (DB and user gone, checked with the mysql client; config, hosts entry and folder gone). Afterwards the downloaded `php-8.5.13` and the backup the upgrade made were removed, so the sandbox matches its starting state.
- **User visual check:** window, pages, tray icon, tooltip, menu, close-to-tray, Quit. The user found the Versions rows misaligned. Fixed in three rounds: a fixed row height and an action column; the card's gap moved out from between rows (it pushed content up; found with a window image); rows 48 pt. Confirmed "looks right".
- **Accessibility** (seen in the UIA tree): fields now carry their names (`.label`), and check boxes no longer read "✓ …" (the mark is a shape).

### Measurements

| What | Value |
|---|---|
| GUI private memory / working set (release, live stack) | 40.8 MB / 64 MB |
| GUI idle CPU, window shown (1 s poll) | 578 ms per 30 s ≈ 1.9% of one core |
| GUI idle CPU, tray only (5 s poll) | 141 ms per 30 s ≈ 0.5% |
| GUI-started PHP watchdog | 2.9 MB private, 11 MB working set |
| `wsv-gui.exe` | 10,686,464 bytes (10.2 MiB) |
| `wsv.exe` | 3,461,120 bytes (−28 KB vs Phase 4) |
| GUI release build (fat LTO) | ~2.5–7 min |

Benchmarks (hyperfine `--warmup 5`, all services up): `--version` 9.6 ms (Node 146.9), `--help` 10.6 ms (143.7), `stack status` 26.3 ms (724.1), `stack list` 12.9 ms (158.3), `site list` 12.4 ms (144.7). All within budget and faster than Phase 4 (11.1 / 11.2 / 31.1 / 13.7 / 12.9).

### Notes for later

- `wsv-gui.exe` has no icon resource yet (the window and taskbar show the default). The tray dot is drawn in code. An `.ico` via a build script or `AppOptions::icon` is a small follow-up.
- Starting at login: `--hidden` exists, but nothing registers it. NSH has `AppOptions::login_item` / `Application.setLaunchAtLogin` for that.
- The visible-window CPU (~2%) is mostly the 1 s status poll plus the ticking uptime text. If that matters, poll every 2 s or skip the MySQL greeting when nothing changed.
- The transition caveat still holds for the GUI: PHP started by `wsv-gui` runs the Rust watchdog, which Node's `stack stop php` doesn't know.
- Free disk space on C: was low (1.2 GB before cleaning). Rebuilding NSH from scratch needs ~2 GB for debug and ~1.7 GB for release.

### Files Modified (Current Session)

- `Cargo.toml`, `Cargo.lock`
- `crates/wsv-core/src/{lib.rs,internal.rs (new),logs.rs (new),process.rs,hosts.rs}`, `crates/wsv-core/src/service/{php.rs,watchdog.rs}`
- `crates/wsv-cli/src/{main.rs,cli.rs}`
- `crates/wsv-gui/Cargo.toml`, `crates/wsv-gui/src/{main.rs,lib.rs,backend.rs,store.rs,model.rs,shell.rs,tray.rs}`, `crates/wsv-gui/src/pages/{mod,dashboard,logs,versions,sites}.rs`, `crates/wsv-gui/src/ui/{mod,theme,controls}.rs`, `crates/wsv-gui/tests/app.rs` (all new)
- `README.md`, `AGENTS.md`, `ai-docs/plans/RUST_REWRITE_PLAN.md`, `ai-docs/prompts/AGENT_PROMPT.md`

### Changes Summary

The desktop app exists: `wsv-gui` (NSH, native Win32) covers the dashboard, logs, versions, sites and the tray, on `wsv-core` only. The core now owns the internal-command protocol shared by both binaries, and has a log module. The GUI is tested headless and by UI Automation on the live stack and in the sandbox, and the user checked it visually. Next: Phase 6 (cutover).
