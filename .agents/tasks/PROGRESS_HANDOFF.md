# Progress Handoff

## Current Session: DONE (only wsv's own sites are sites; the generated admin password is shown; lower-case names; released as v0.3.3; the update button released as v0.3.4). The new site's password card is on `main`, not released

Earlier sessions: `git log -p -- .agents/tasks/PROGRESS_HANDOFF.md`.

### Decisions

- **What is a site:** one with a record (`<data dir>/sites/<name>.json`). No marker file in project folders. The user moved the document root to `D:/projects` and all 54 projects there were listed as sites, and `site delete` would have accepted them. A folder without a record counts only if wsv's own Nginx config for that name serves that very folder (`site::older_site`: sites from before the records).
- Any other folder is refused by `info`, `delete`, `https` and `php`, and takes no name or domain. Its own folder still can't be used for a new site unless it is empty.
- `site::slug` always gives lower case ("WP" becomes `wp`, `wp.local`); the typed text stays the default title. Existing sites keep their names.
- The GUI's generated admin password was lost when the form closed (core reports only a password it generated itself). v0.3.3 showed it in the result's toast, but only 3 toasts fit, so newer ones could push it out. Now (after v0.3.4) `NewSite::generated_password` and `Done::login` put it in `Store::logins`, and the site's page shows a card with username and password (`pages/site.rs::login_card`) until **I've saved it**, the site's deletion, or wsv quits. In memory only, never on disk. The page isn't left for the Overview while the card shows, even if the site list fails. A typed password isn't shown again.

- **Update button** (after v0.3.3): the sidebar's text link became a button above Logs and Settings (`shell::update_button`). One press installs and restarts (`Subject::Wsv` marks the job), with the progress on it; on the rail its glyph and a dot stay. A copy that can't replace itself opens Settings. Outlined, not filled: the filled violet is the page's primary action. The release notes stay in Settings.

- **Settings layout** (goes into 0.3.5, not released): one card (`ui::panel`) per group, all as wide, one under another in a 900 point column (`size::SETTINGS_MAX`), with the group's name in its `card_head`, as on every other screen: `pages/settings.rs::group`. The first version had the names outside the cards, at their left; the user found that odd (a second sidebar). wsvd's and the CA's state and buttons are in their card's head, `ui::setting`, `ui::setting_item`. A version without cards was dropped because it didn't match the other screens; no lines between rows, the user found them too many. The options are switches, wsvd shows only the buttons that apply, Recent activity folds, paths are cut in the middle with a tooltip. Checked headless, then in a real window (sandbox) at 1920, 1150 and 800 wide, wsvd stopped and running, with a long path (`.agents/screenshots/settings-*.png`, local). Not seen: the path's tooltip. Its fold arrow then got the direction of the new-site form's (tests only since).

### Verified

- fmt, clippy `-D warnings` (Windows, Linux, macOS targets): clean. Tests: 8 + 159 + 19 + 40 passed for v0.3.3; the GUI's are 19 + 42 with the update button.
- Update button in a real window (a throwaway build with a faked update, sandbox data, its own app id), at 1920, 1000 and 800 wide, idle and downloading: `.agents/screenshots/update-button.png` (local). Not run: a real update through it.
- Release v0.3.3: dry run first, then published; `latest.json` of the latest release said 0.3.3. v0.3.4: the same way; the feed says 0.3.4.
- Sandbox CLI: `site create WP` made `www/wp`; a folder of the user's was not listed, and create over it and delete of it were refused; a site without its record was still listed and deleted.
- Live, read-only: `site list` shows only `wp`; `site info multay-one` is refused.
- Site creation through the installed 0.3.2 GUI (`http://wp.local`, `D:/projects/wp`) worked; front page, a post, REST API and the login page load.

- Password card: workspace tests 8 + 159 + 19 + 45 passed, clippy (Windows) clean. A real create through the GUI's backend in the sandbox (started by a throwaway build, not the form): the password on the card logged in to wp-admin, a wrong one didn't. Pictures at 1920 and 800 wide: `.agents/screenshots/new-site-password.png` (local).

### Still to do

- Release 0.3.5 (the version is bumped, nothing is published) with the password card and the Settings layout; ask first.
- Not tried: a real update through the new button (the first is from 0.3.4 to whatever comes next).
- Not in the catalog: the MySQL 9.7 LTS line.
- Optional: the tray's site list (ask first); download updates in the background; "Skip this version"; `wsv self-update` for CLI-only users; an uninstaller.

### Notes

- UI Automation's `SetValue` moves the focus into the field: what the user types elsewhere at that moment lands in wsv's form. Tell the user before driving their window.
- `C:\tools\wsv-sandbox\sandbox-env.ps1` still calls `D:\cargo-target\release\wsv.exe`, which no longer exists. Dot-source it and run `D:\cargo-target\wsv\release\wsv.exe` directly.
- Disk cleanup: the cross-target folders and the sandbox's test sites were removed; sandbox MySQL is stopped. Free: C: 41.3 GB, D: 95.8 GB.
