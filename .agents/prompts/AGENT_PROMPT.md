# Agent Prompt

You are working on wsv (`C:\tools\wsv`), a local web stack manager for Windows: a CLI (`wsv`) and a desktop app (`wsv-gui`), both in Rust. The latest release is v0.3.5.

## Before you start

1. Read `AGENTS.md` (the project's rules) and `.agents/tasks/PROGRESS_HANDOFF.md` (the last session: decisions, open points, notes).
2. Run `git status` and check that no other session is working in this folder. If there are changes you didn't make, leave them alone and ask me.
3. Use PowerShell 7 (`pwsh`) only. Answer me in Indonesian; code, docs and commits stay in English.

## Tasks

Do these in order, each one finished (code, tests, README, commit, push) before the next. If the session ends early, leave the rest in this file.

### 1. Uninstaller

There is no way to remove wsv cleanly today.

- Add `wsv uninstall`, a script `scripts/uninstall.ps1` that works even when wsv itself is broken, and an entry in Windows' "Installed apps" (per user, no admin rights), written by `scripts/install.ps1` and kept correct after an app update.
- Remove what wsv installed: `%LOCALAPPDATA%\Programs\wsv`, its user `PATH` entry and the Start Menu shortcut. Quit the app and stop wsvd and the PHP watchdog first. Only a folder with the `.wsv-app` marker may be deleted.
- Show what will be removed and ask before doing it (`--yes` skips the question).
- Keep by default, and say so: the sites and their databases, the stacks in `C:/tools`, configs in `C:/ProgramData`, and wsv's data folder. Offer the leftovers of wsv's own as separate choices, off by default: the data folder, the stored MySQL root password, the trusted local CA, wsv's hosts entries.
- Never delete a site folder or a database here.

### 2. MySQL 9.7 LTS in the catalog

- Add the branch with `pwsh scripts/update-catalog.ps1 -Add mysql=<newest 9.7 patch>` (`-DryRun` first). 8.4 stays the default.
- Find out what happens to the data folder when switching 8.4 to 9.7 and back. MySQL upgrades its data and can't go back, so `wsv stack use` and the app must warn before the switch and name a backup command, or refuse a downgrade that would break the data.
- Test install, start, creating a site and both switches in the sandbox.

### 3. "Skip this version"

- In Settings > Updates, next to Install. The skipped version no longer shows in the sidebar button, the tray or a notification; the next newer version does.
- Save it in `settings.json` (`wsv-core/src/settings.rs`). **Check now** still shows a skipped version, with a way to undo the skip.

### 4. Download updates in the background

- When a check finds a newer version, download it quietly, so **Update & restart** only has to install it. Never install without my click.
- Verify the file against the signed manifest's SHA-256 again right before installing. Delete old or partial downloads. A failed download stays silent and falls back to today's behavior.
- Don't download a skipped version. Add a switch in Settings > General, on by default.

### 5. `wsv self-update`

- For people who use only the CLI: check, show the version and notes, ask, install. Flags: `--check`, `--yes`, `--json`.
- The same guarantees as the app: signed manifest, SHA-256, only a folder with `.wsv-app`, a running exe renamed aside. Tell the user to restart an open `wsv-gui`.
- `AGENTS.md` keeps `nsh-updater` out of the CLI, and the CLI must not pull in `tokio`. Look first at how to share the check and the signature verification through `wsv-core`; if that rule has to change, ask me.

### 6. Sites in the tray menu

- A **Sites** submenu: each site opens in the browser. Only sites wsv made. No submenu when there are none, and a sensible limit when there are many ("All sites…" opens the app).
- Rebuild the menu only when the list changes, as `tray.rs` does for the services.

## Rules that matter most here

- **My live stack:** only read-only commands against `C:/tools/*`. Ask before you start, stop or restart a live service or replace my installed wsv. Test in `C:\tools\wsv-sandbox`: dot-source `sandbox-env.ps1`, then run `D:\cargo-target\wsv\release\wsv.exe` directly. Test the uninstaller only on a throwaway copy, never on my install.
- **Design:** every screen must look like part of the same app. Reuse `ui::panel`, `card_head`, `size::*` and the existing buttons and switches. Card titles go inside the card. Few horizontal lines.
- **Real window:** check GUI changes in a real window at 1920x1032, about 1150 and 800 wide, and send me pictures. Ask me first whether the laptop is free: a window takes the focus. Start the app from the terminal panel, with its own app id and the sandbox's data.
- **Before calling a task done:** fmt, clippy `-D warnings`, all tests, and a real run.
- **Versions:** keep the stacks and all crates on their newest versions, majors included.
- **Releases:** don't publish without my yes. Suggest one when a useful set of tasks is done.
- **When you finish:** update the handoff and this file (what is left, or "Waiting for user's instruction."), clean up, commit and push.

## Also open

- The sidebar's **Update & restart** button has not been confirmed with a real update (0.3.4 to 0.3.5). Ask me how it went.
- The tooltip with the whole path in Settings has not been seen in a real window.
