# Progress Handoff

## Current Session: GUI parity with the CLI's `config mysql-password`, `config ca` and `site info` (DONE)

The user asked which CLI features the GUI lacks, and to add the ones worth having there.

### Decisions

- **The CLI-only list**, checked command by command against the GUI's pages:
  - Missing and worth adding (done this session): `config mysql-password` (set, change MySQL's own, delete), `config ca` (status, trust, untrust), `site info`.
  - Already in the GUI: `stack status/start/stop/restart` (Dashboard), `stack install/list/use` incl. PHP `--no-activate` (Versions), `site create/delete/https/php`, `site wp-versions` (create form), `supervisor *` (Settings), `config document-root` (Settings).
  - CLI-only by nature, not added: `completions`, `stack install --system` (Linux only; the GUI is Windows-only), `--json`/exit codes, the interactive menu, `stack install` with no stack (first-time setup of nginx+php+mysql; the Versions page installs each).
- **The password flow is shared, not copied.** `wsv-core/src/secrets.rs` gained `password_state`, `mysql_running`, `current_mysql_root` (stored, env, empty: the one MySQL accepts) and `set_mysql_root(cfg, new, current)` (non-interactive: if MySQL runs, verify `new` or change MySQL's root password from the known or given current one; then store). The CLI's interactive `sync_server_password` now uses `mysql_running` and `current_mysql_root` too. MySQL not running: the GUI stores it unchecked and says so (notice kept until dismissed), as the CLI's default "save anyway".
- **GUI layout:** a "MySQL and HTTPS" section on Settings (two cards in the same auto-fit grid as the supervisor row); a **Details** button on each site row opening a panel under it (like the PHP picker). The fields clear on Store, so no secret stays on screen; Forget asks first, inline (no modal).

### Done

- `wsv-core/src/secrets.rs`: `PasswordState`, `ServerChange`, `password_state`, `mysql_running`, `current_mysql_root`, `set_mysql_root`.
- `wsv-cli/src/config.rs`: uses the new helpers (no behavior change).
- `wsv-gui/src/backend.rs`: `Backend::{password_state, set_mysql_password, forget_mysql_password, ca_status, trust_ca, site_info}` (defaults, so fakes need only what they use); `Core` implements them; re-exports `CaStatus`, `PasswordState`; the "password needed" hint points at the Settings page.
- `wsv-gui/src/model.rs`: `Ca` and `SiteInfo` (label/value rows, PartialEq) from `CaStatus` / `SiteDetails`; `short_utc`.
- `wsv-gui/src/pages/settings.rs`: `mysql_card` (pill Stored / From the environment / Not set; New + Current (optional) fields; Store password; Forget with inline confirm), `ca_card` (pill Trusted / Not trusted / Not made yet; name, trust store, expiry, SHA-256, files; Trust / Make and trust, Remove trust, Show file; `platform::BROWSER_TRUST_NOTE`), `card_header`.
- `wsv-gui/src/pages/sites.rs`: `Panels` (php + details signals, keeps `site_row` at 7 args), **Details** button + `details_panel` (rows, **Open Nginx config**, Close). The row's button group now has `max_w(relative(1.0))`: with six buttons it ran past the card at 800 px; now it wraps inside.
- `wsv-gui/tests/app.rs`: fake implementations + 3 tests (`settings_store_and_forget_the_mysql_password`, `settings_trust_the_local_ca`, `site_details_open_under_the_row`).
- `README.md`: Settings and Sites bullets of the desktop app section.
- Reinstalled the global `wsv` and `wsv-gui` (user approved).

### Verified

- fmt, clippy `-D warnings` (Windows, x86_64-linux-gnu, aarch64-apple-darwin), `cargo test` (core 155, CLI 13, GUI 31), Linux tests in WSL (musl), `scripts/bench.ps1` (version 12.8 ms, status 27.6 ms, list 15 ms: unchanged).
- Real CLI, sandbox MySQL (port 3307, credential `wsv:sandbox-test`): `config mysql-password --password-stdin -y` changed MySQL's root password from empty to a test one (checked with `mysql.exe`) and back.
- Real GUI (release build, sandbox env, UI Automation + `PrintWindow`) at 1920×1032, 1150 and 800: Store password changed the sandbox MySQL's password (verified with `mysql.exe`), a wrong current password gave "MySQL rejects the current root password given." with its fix; Details on a site row; the CA card showed the sandbox CA (Not trusted). **Trust was not pressed for real**: it would add a root CA to the user's store (same core call as `wsv config ca --trust`; wiring covered by the headless test).
- Sandbox restored: root password empty again (stored ""), MySQL stopped as found, test folder removed. Live stack untouched.

### Still to do

- Nothing for this task.

### Notes

- **Environment, this session:** (1) the D: paging file was missing again at boot (commit limit 14.8 GB, 0.2 GB free); rustc then fails with "found invalid metadata files for crate `core`" / "only metadata stub found", which looks like a broken toolchain but isn't. Added it live (user approved) with the `NtCreatePagingFile` script; after the later reboot Windows created it by itself. (2) A **Visual Studio 2026 update** ran mid-session: it removes the Windows SDK while it works and leaves VS hidden from `vswhere` (`isComplete: false`), so linking fails with "linker `link.exe` not found" and `vswhom-sys` fails. Nothing to fix in wsv: wait for the installer (`Get-Process setup`; elevated, so `Wait-Process` can't watch it) or the reboot it asks for.
- Piping into the sandbox's `wsvs` *function* does not reach wsv's stdin (`'pw' | wsvs config mysql-password --password-stdin` reads an empty line): call `D:\cargo-target\release\wsv.exe` directly for stdin.
- Disk cleanup: `cargo clean --profile dev` (3.1 GiB) and the Linux/macOS target folders; C: 31.2 GB free (unchanged), D: 92.8 → 96.6 GB free. No `*.bak-*` folders; `release/` kept.
