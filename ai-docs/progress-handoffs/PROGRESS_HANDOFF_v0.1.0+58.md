# Progress Handoff

## Current Session: GUI information architecture: a Stack page per service (DONE)

The user found the GUI un-integrated: MySQL is on the Dashboard, but its setting (the root password) lived on Settings; "Versions" in the sidebar read oddly. Asked to decide where settings belong.

### Decisions

- **Settings is for wsv itself; a service's settings live with the service.** The sidebar is now Dashboard, Sites, **Stack**, Logs, Settings (`store::Page::Stack` replaces `Versions`).
- **Stack page = one service at a time** (segmented tabs Nginx … Mailpit, `store.focus`): the service's card (state, Start/Stop/Restart, **Logs**), its own settings (MySQL: the **Root password** card, moved from Settings), a **Configuration** card (its config files/folders: Open in the default app / Show / Open folder), then its **Versions** card (the old Versions page's rows, unchanged behavior).
- **Dashboard → Stack**: each service card has a gear button (**Manage**, icon-only with a tooltip and accessible name) in its header; a not-installed optional service's **Install…** opens the same page. A text "Manage" button in the action row wrapped onto its own line at 1920 px (four cards per row), hence the header gear.
- **Logs follows the focus**: the Logs page opens on the service last chosen on Stack (or Logs); the Stack card's **Logs** button jumps there.
- **Settings**: Supervisor (unchanged), then **HTTPS** (the local CA) and **Locations** side by side.
- Nginx's config test stays on the Dashboard (a stack-wide action there already).

### Done

- `wsv-core/src/service/mod.rs`: `ConfigEntry` + `config_files(cfg, kind)`: Nginx `conf/nginx.conf` and the site-config folder (its `config_dir`), PHP `php.ini` (+ `php-fpm.conf` on Unix), MySQL `my.ini`, Redis/Valkey their `RunSpec` config file, then the install folder; missing ones are left out. Unit test.
- `wsv-gui`: `pages/versions.rs` → `pages/stack.rs` (git mv; page, config card, MySQL password card moved from `settings.rs`); `dashboard.rs` `service_card(store, kind, on_stack)` reused by Stack; `ui/controls.rs`: `card_header`, `warning` (moved from settings), `icon_btn` (glyph-only button with tooltip via `Interactive::tooltip` on a wrapping view; `ButtonElement` has no `tooltip`), `icons::LAYERS`; `store.rs`: `Page::Stack`, `focus`, `show(page, kind)`; `backend.rs`: `Backend::config_files`; texts that said "Versions page" / "Settings page" (backend hint, Sites PHP note).
- Tests (`tests/app.rs`): Versions tests go through `nav-stack` + `stack-<id>`; the MySQL password test starts from the Dashboard's `manage-mysql`; new `stack_shows_a_services_config_files_and_leads_to_its_logs`.
- README (Desktop app section), `wsv-gui` crate description.

### Verified

- `cargo fmt --check`, clippy `-D warnings` (Windows, `x86_64-unknown-linux-gnu`, `aarch64-apple-darwin` for core+cli), `cargo test --workspace` (GUI: 32 headless tests).
- Real window (release build of a temporary example with its own app id beside the user's running `wsv-gui`, live stack read-only, UI Automation + `PrintWindow`; example removed): Dashboard, Stack (MySQL: service, root password, my.ini, versions; Nginx: nginx.conf, site configs, install folder; PHP), Settings at 1920×1032, Stack at 1150 and 800. Fixed on the way: the Dashboard's text "Manage" wrapped onto its own line (→ header gear); at 1150 a config row's **Show** wrapped under a long path (→ the buttons stay together, the path truncates). No service was started or stopped.
- Global `wsv-gui` and `wsv` reinstalled (the user agreed; their window was closed and relaunched), `wsv stack status` OK, `pwsh scripts/bench.ps1 -Installed`: 17–20 ms, as before.
- Disk cleanup: `cargo clean --profile dev` (4.4 GiB), the linux-gnu and aarch64-apple-darwin check folders; free afterwards C: 29.8 GB, D: 97.9 GB.

### Still to do

- Nothing for this task.

### Notes

- The CLI is unchanged; `service::config_files` is used by the GUI only (a `wsv stack config <service>` command could reuse it if wanted).
