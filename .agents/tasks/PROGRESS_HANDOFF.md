# Progress Handoff

## Current Session: uninstaller, MySQL 9.7 LTS, skip a version, background downloads, `wsv self-update`, sites in the tray, continued downloads (released as v0.4.0)

Earlier sessions: `git log -p -- .agents/tasks/PROGRESS_HANDOFF.md`.

### Decisions

- **Uninstaller:** `wsv uninstall`, `scripts/uninstall.ps1` (works without wsv) and the "Installed apps" entry. It removes only a folder with `.wsv-app`; wsv's leftovers (data, MySQL password, CA, hosts) are separate choices, off by default. Sites, databases, stacks and their configs always stay.
- **MySQL lines:** a switch to a newer line (8.4 to 9.7) needs a yes, after a warning that names a backup command (`install/mysql_upgrade.rs`, `Reporter::confirm_upgrade`; `--yes` in the CLI, a box in the app). A downgrade is refused, with the commands that put the `.bak-*` data back. "The version to install" is the catalog's default, never its newest, so 9.7 is never pushed on anyone.
- **Skip this version:** `updates.skipped` in `settings.json`. `Store::offer()` is what the sidebar, tray and notification use; Settings shows the skipped version too, with **Don't skip**.
- **The updater is wsv's own now** (`wsv-core/src/update.rs`), shared by the app and the CLI. `nsh-updater` is gone from the tree: it pulled in tokio, and only its signature format was needed (Ed25519 over a prefix plus the manifest), which graviola verifies. The rule "no nsh-updater in the CLI" stands. `nsh update-manifest` still writes the manifest in `release.ps1`.
- **Background download:** `<data dir>/updates/wsv-<ver>.zip`, verified when it arrives and again right before installing. Old, skipped and partial files are deleted. A failure is silent and tried again at the next check. Switch `updates.download`, on by default. A copy that can't update itself downloads nothing.
- **Broken downloads continue** (`install/download.rs`): reconnect with a Range request, five growing pauses, any progress starts them over. A stack's part stays as `<version folder>.<n>.download` when the network fails, and the next try continues it. wsv's own update and WordPress only continue within one run. The checksum always covers the whole file.
- **Tray:** a **Sites** submenu, at most 15 (`model::TRAY_SITES`), then **All sites…**. Sites are read again every 60 polls, so ones made with the CLI appear.

### Verified

- fmt; clippy `-D warnings` on Windows, Linux and macOS targets: clean. Tests: 10 (cli) + 179 (core) + 17 + 51 (gui) pass. No tokio in the CLI's tree.
- Uninstaller: real runs on throwaway copies.
- `wsv self-update`: a throwaway copy built as 0.3.4 updated itself to the published 0.3.5 (check, `--json`, refusal without `--yes`, refusal for a copy without `.wsv-app`, install, "Installed apps" version, from a download that waited, and with a changed one, which it refused).
- MySQL in the sandbox: 8.4 to 9.7 with a WordPress site, a new site on 9.7, the refused downgrade, the way back it names, the backup command as root (on a throwaway server). A wsv killed in the middle of the download continued it.
- Real window (sandbox data, own app id) at 1920, 1150 and 800: Settings with an update, skipped, and downloaded in the background; MySQL's upgrade box; the tray's Sites menu opening a site in the browser; the tooltip of a cut path. Pictures: `.agents/screenshots/` (local).
- Release v0.4.0: dry run first, then published; the feed says 0.4.0 and the zip matches the signed manifest.

### Still to do

- **The install and uninstall scripts fail in Windows PowerShell 5.1,** the only one Windows 11 ships with: `install.ps1` uses `Invoke-WebRequest -MaximumRetryCount` (PowerShell 6.1+), `uninstall.ps1` a ternary (7+). Found by reading, not run there. First task in `AGENT_PROMPT.md`.
- **The website** (`D:\projects\wsv-website`, its own repository and session; last changed 2026-12-22) lacks what v0.4.0 brought, its screenshots are older, and its fallback release is v0.3.1. Its `PowerShell 7` wording changes once the scripts run in 5.1.
- **MySQL 9.7 for Linux and macOS** (Apple silicon) was hashed after v0.4.0: in the catalog on `main`, in the next release. Those builds were not run, only hashed; there is no Intel Mac build upstream.
- **NSH 0.11.1** and smaller crate updates are out (this release has NSH 0.10.1). Left out of v0.4.0 because what was tested is 0.10.1.
- Not tried: the app reopening after an update installed from its button (the install itself works; the published 0.3.5 ignores `WSV_GUI_APP_ID`, so the test copy handed over to the user's app). The user's own update from 0.3.5 to 0.4.0 shows it: ask how it went.
- Uninstaller, not tried: the interactive questions, Uninstall pressed in the real Windows Settings, the administrator prompt for hosts entries.
- The switch to 9.7 through the app's button was not run to the end (the box and Cancel were; the CLI ran both ways).

### Notes

- To test an update for real: build with a lower `version` in `Cargo.toml`, put the programs and a `.wsv-app` in a throwaway folder, and set `LOCALAPPDATA`, `WSV_REGISTRY_ROOT`, `WSV_START_MENU` and `WSV_DATA_DIR`.
- UI Automation's `SetValue` moves the focus into the field: what the user types elsewhere at that moment lands in wsv's form. Tell the user before driving their window.
- `C:\tools\wsv-sandbox\sandbox-env.ps1` still calls `D:\cargo-target\release\wsv.exe`, which no longer exists. Dot-source it and run `D:\cargo-target\wsv\release\wsv.exe` directly.
- Disk cleanup: the cross-target folders, the sandbox's test sites, MySQL 9.7 in the sandbox and the throwaway copies are gone; sandbox services are stopped. Free: C: 28.7 GB, D: 85.8 GB.
