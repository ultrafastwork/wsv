# Progress Handoff

## Current Session: Phase 8, the supervisor (`wsvd`) and the GUI's Settings page — DONE

The previous session (Start from an All-in-One WP Migration backup, `.wpress`) is archived in `PROGRESS_HANDOFF_v0.1.0+53.md`.

### Decisions (the user's, 2026-11-27, in one dialog)

- **Model A, "clients act, wsvd keeps"** (not "wsvd runs everything"): `wsv` and `wsv-gui` still start and stop services themselves (UAC, sudo, prompts and progress unchanged; services never depend on wsvd and survive it), then tell wsvd what should run (`want`); while working on a service they **hold** it, so wsvd never restarts one under them.
- **Opt-in auto-start, as options on a new Settings page** (the user asked for a settings page): `settings.json` in the data folder, `supervisor.auto_start` (default off) and `supervisor.restart_crashed` (default on). With auto-start, `wsv stack start`, the GUI's Start buttons and opening the GUI start wsvd. No login item.
- **The GUI takes its status from wsvd's push** while it runs and polls when it doesn't.

### Done

- `wsv-core/src/supervisor/`:
  - `mod.rs`: `Info`/`Watch`/`Event`/`Update` types; client calls `info`, `want`, `hold` (a guard; the connection is the hold), `reload`, `subscribe`, `start`, `auto_start`, `stop`; `control(cfg, kind, Control, r)` = want(false) before a stop, hold, start/stop/restart, want(true) after a successful start; `endpoint` (pipe/socket per data folder: sha256 of the normalized data dir); `daemon_exe` (copy to `<data>/bin/wsvd[.exe]`, else the current exe). Client exchanges run on a helper thread with a timeout (3 s; a hold 60 s, since it waits for a restart under way).
  - `protocol.rs`: JSON lines; requests `hello`, `want`, `hold`, `subscribe`, `reload`, `shutdown`; 1 MiB line limit.
  - `policy.rs`: `Keeper` (pure, unit-tested): restart at once, then 2/4/8/16 s; give up after 5 restarts within 10 minutes; `want` resets; `pause` while held; restart off → `Dropped` (reported, no longer kept).
  - `daemon.rs`: binds (exits 0 if another runs), adopts what runs, tick every 2 s (1 s with subscribers): `status_of` the kept services (all services with subscribers), restart `Stopped` ones (a `LogReporter` writes the steps to the log), push `Update` lines to subscribers; a thread per connection; holds wait on a condvar for a restart under way; `shutdown` exits (services keep running). Events (last 50) also go to `logs/wsvd.log` (the watchdog's `Log`, now `pub(crate)`).
- `platform`: `IpcListener`/`ipc_connect`/`ipc_endpoint`/`IpcStream`. Windows: named pipe `\\.\pipe\wsv-wsvd-<key>`, protected DACL for the user's SID, `FILE_FLAG_FIRST_PIPE_INSTANCE` (a second owner gets `AddrInUse`), `PIPE_REJECT_REMOTE_CLIENTS`, byte mode; clients open with `SECURITY_IDENTIFICATION` and wait on `ERROR_PIPE_BUSY`. Unix: `UnixListener` at `<data>/wsvd.sock`, mode 0600, a stale socket is removed. `other.rs` stubs. New windows-sys features: `Win32_System_IO`, `Win32_System_Pipes`, `Win32_Storage_FileSystem`.
- `settings.rs` (new): `Settings { supervisor: { auto_start, restart_crashed } }`, load (defaults on a missing/bad file), save (temp file + rename).
- `internal`: `wsvd` (no arguments) runs the daemon. `process`: `SUPERVISOR_EXE` ("wsvd") gets its command lines read (a watchdog started from wsvd.exe when the watchdog copy is locked).
- `ServiceStatus`, `PoolStatus`, `PortStatus`, `ProcessInfo`, `State`, `ServiceKind`, `Minor` now also deserialize (the push).
- `install::activate` holds the stack while it swaps it (installs and `stack use`).
- CLI: `wsv supervisor status|start|stop|restart|enable|disable|config [--auto-start on|off] [--restart-crashed on|off]` (`supervisor.rs`; `status` exits 3 when not running, warns when wsvd runs an older version); `stack start/stop/restart` go through `supervisor::control`, and `start`/`restart` auto-start wsvd (JSON `supervisor: {started, pid|error}`); `stack status` asks wsvd in parallel and prints "wsvd keeps … running (PID n)" plus any service it gave up on (JSON `supervisor: {pid, version, keeps, gave_up}`). Menu: "Supervisor (keep services running)".
- GUI: `Backend` gained `subscribe` (a `Feed`), `supervisor`, `settings`, `save_settings`, `supervisor_start/stop`, `auto_start`, `supervisor_log`, `locations` (defaults for fakes); `Core::act` uses `supervisor::control` and auto-starts. `Store`: `supervisor`, `pushed`, `settings` signals; `watch()` (subscribe and apply updates; polling resumes when the feed ends), `start_up()` (auto-start then watch), `poll_supervisor`, `load_settings`, `save_settings`, `supervisor_job(Action)`; a job's end re-watches. `lib.rs`: no polling while pushed; tries to subscribe every 5 s. `model::services` adds "Supervisor: keeps it running" (detail) or the gave-up issue; `model::Sup` for the page. New **Settings** page (`pages/settings.rs`): wsvd card (pill, PID/uptime/version, what it keeps, outdated/gave-up warnings, the two options saved as ticked, Start/Stop/Restart/Open log), Recent activity (newest 12), Locations (data folder, settings file, wsvd log, document root, each with Show). Logs page: a **wsvd** tab. Dashboard subtitle says when the status comes from wsvd. Icons `SETTINGS`, `SHIELD`.
- Docs: README (usage, a Supervisor section, the GUI's Settings/Logs, app memory 72 MB measured now), the plan (Phase 8 ticked with the design), AGENTS.md (commands, layout, the internal command, a supervisor rule).

### Verified

- `cargo fmt --check`; clippy `-D warnings` for Windows, `x86_64-unknown-linux-gnu`, `aarch64-apple-darwin`, `x86_64-apple-darwin`; `cargo test --workspace`: core 149 (+10: policy ×3, protocol ×2, endpoint, the real pipe round trip + single owner, no-supervisor no-ops, settings, internal), CLI 8 (+1), GUI 13 unit (+1) + 26 headless (+3: Settings saves options and starts/stops wsvd, pushed status replaces polling and falls back, the wsvd log tab). Core tests in WSL (musl): 144 passed (the round-trip test first failed there: the second bind's probe connection reaches the listener as an empty connection; the test now skips it as the daemon does). `cargo tree -p wsv-cli -i tokio`: none.
- Sandbox (release builds, sandbox data folder = its own pipe): wsvd adopted MySQL/Redis/Mailpit; Redis and Mailpit killed by PID → restarted within ~1 s; `stack stop redis` not restarted; `stack restart mailpit`/`mysql` raised no "stopped unexpectedly" (holds); a crash loop on Redis → 5 restarts then "gave up" (status and `stack status` say so), `stack start` keeps it again; `--restart-crashed off` → only reported; `supervisor stop/enable`, auto-start from `stack start`. With the live Nginx/PHP stopped for a moment: sandbox PHP (watchdog + workers killed) and Nginx (master + worker killed) restarted by wsvd within ~1 s, HTTP 200; the new watchdog ran from `wsv-php-watchdog.exe`. Live Nginx/PHP started again with the global wsv.
- Real window (release GUI with the sandbox environment, UI Automation + `PrintWindow`): Dashboard pushed ("Live status from wsvd…", "Supervisor: keeps it running" badges) at 1920×1032; Settings at 1920×1032, 1150 and 800 px (two cards side by side when wide, stacked when narrow); a Redis crash appeared in Recent activity; ticking the options wrote `settings.json` and wsvd logged "Settings changed"; Stop/Start wsvd from the page, the app re-subscribed; the wsvd Logs tab.
- WSL (musl release): `supervisor start/status/stop` with a temp data folder (socket `srw-------`, copy `bin/wsvd`); Mailpit killed (`kill -9`) → restarted.
- Cost (sandbox, 30 s): wsvd idle keeping 3 services 0.62% of one core, 1.8 MB private, 5 threads; with the GUI subscribed wsvd 1.61%, the GUI 0.52% (vs 2.03% when the GUI polls alone), GUI 72 MB private.
- `scripts/bench.ps1 -Installed` (before the reinstall): `stack status` 33.2 vs 32.6 ms, `stack list` 16.7 vs 16.1, `site list` 15.4 vs 15.1, `--version` 13.8 vs 13.7, `--help` 14.3 vs 14.1 (noise). Sandbox `stack status` with a wsvd answering 33.1 ms vs 33.6 without. Release `wsv.exe` 5.72 MiB.
- Global `wsv` and `wsv-gui` reinstalled (the user approved in a dialog; PHP stopped and started with the global wsv). Live: Nginx, PHP, MySQL running as found; no live wsvd (auto-start off, no live `settings.json`). Sandbox: services stopped, wsvd stopped, its `settings.json` removed.

### Still to do

- Nothing for Phase 8. Possible later, if the user wants: a tray notification when wsvd restarts or gives up on a service; restarting a service that stays `Degraded` (wsvd acts only on `Stopped`); macOS: a restart of the root Nginx needs `sudo -n` to work without a password (otherwise it fails and is reported).

### Notes

- The auto-mode check refused `Stop-Process -Name …` (too broad) and the global reinstall; killing exact sandbox PIDs (checked against the sandbox install path) was allowed, the reinstall after the user's approval in a dialog.
- The UI Automation/`PrintWindow` helper (`gui.ps1`) and the WSL crash script lived in the session scratchpad.
- After upgrading wsv, a running wsvd keeps the old code (it runs from its copy): `wsv supervisor restart`; `supervisor status` and the Settings page point it out when the versions differ.
