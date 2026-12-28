# Progress Handoff

## Current Session: DONE (only wsv's own sites are sites; the generated admin password is shown; lower-case names; released as v0.3.3; the update button released as v0.3.4)

Earlier sessions: `git log -p -- .agents/tasks/PROGRESS_HANDOFF.md`.

### Decisions

- **What is a site:** one with a record (`<data dir>/sites/<name>.json`). No marker file in project folders. The user moved the document root to `D:/projects` and all 54 projects there were listed as sites, and `site delete` would have accepted them. A folder without a record counts only if wsv's own Nginx config for that name serves that very folder (`site::older_site`: sites from before the records).
- Any other folder is refused by `info`, `delete`, `https` and `php`, and takes no name or domain. Its own folder still can't be used for a new site unless it is empty.
- `site::slug` always gives lower case ("WP" becomes `wp`, `wp.local`); the typed text stays the default title. Existing sites keep their names.
- The GUI's generated admin password was lost when the form closed (core reports only a password it generated itself). `NewSite::generated_password` and `Done::password` now show it in the result's toast, with a copy button, until dismissed. A typed password isn't shown again.

- **Update button** (after v0.3.3): the sidebar's text link became a button above Logs and Settings (`shell::update_button`). One press installs and restarts (`Subject::Wsv` marks the job), with the progress on it; on the rail its glyph and a dot stay. A copy that can't replace itself opens Settings. Outlined, not filled: the filled violet is the page's primary action. The release notes stay in Settings.

### Verified

- fmt, clippy `-D warnings` (Windows, Linux, macOS targets): clean. Tests: 8 + 159 + 19 + 40 passed for v0.3.3; the GUI's are 19 + 42 with the update button.
- Update button in a real window (a throwaway build with a faked update, sandbox data, its own app id), at 1920, 1000 and 800 wide, idle and downloading: `.agents/screenshots/update-button.png` (local). Not run: a real update through it.
- Release v0.3.3: dry run first, then published; `latest.json` of the latest release said 0.3.3. v0.3.4: the same way; the feed says 0.3.4.
- Sandbox CLI: `site create WP` made `www/wp`; a folder of the user's was not listed, and create over it and delete of it were refused; a site without its record was still listed and deleted.
- Live, read-only: `site list` shows only `wp`; `site info multay-one` is refused.
- Site creation through the installed 0.3.2 GUI (`http://wp.local`, `D:/projects/wp`) worked; front page, a post, REST API and the login page load.

### Still to do

- Not tried: a real update through the new button (the first is from 0.3.4 to whatever comes next).
- Not checked: the password toast in a real window (only headless), and a full GUI create with the installer on this build (the sandbox needs port 80, which the live Nginx holds).
- Not in the catalog: the MySQL 9.7 LTS line.
- Optional: the tray's site list (ask first); download updates in the background; "Skip this version"; `wsv self-update` for CLI-only users; an uninstaller.

### Notes

- UI Automation's `SetValue` moves the focus into the field: what the user types elsewhere at that moment lands in wsv's form. Tell the user before driving their window.
- `C:\tools\wsv-sandbox\sandbox-env.ps1` still calls `D:\cargo-target\release\wsv.exe`, which no longer exists. Dot-source it and run `D:\cargo-target\wsv\release\wsv.exe` directly.
- Disk cleanup: the cross-target folders and the sandbox's test sites were removed; sandbox MySQL is stopped. Free: C: 41.3 GB, D: 95.8 GB.
