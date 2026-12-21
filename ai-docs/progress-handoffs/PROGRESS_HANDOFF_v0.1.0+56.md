# Progress Handoff

## Session: editable document root (2026-11-28)

The user asked whether the Settings page's Locations should be editable. Answer agreed on: only the **document root** is a real preference. The data folder holds `.env` and `settings.json` itself (a setting can't move it; `WSV_DATA_DIR` stays an env override), and the settings file and supervisor log live inside it. The user said "do it".

### Decisions

- The document root is stored as `DOCUMENT_ROOT` in wsv's existing `.env` (`Config::env_path`), not in `settings.json`: one source of truth that the CLI, the GUI and the old env-var mechanism already read. A `DOCUMENT_ROOT` in the process environment still wins; wsv then refuses to change it (error + hint) and the GUI row is locked with a warning caption.
- Changing it moves nothing. Every site record holds its full path, so existing sites keep working; the result lists them (`kept`) and the unrecorded folders of the old root that stop being listed (`unlisted`).
- A chosen folder is created if missing; `--reset` / **Use default** removes the line from `.env` and does not create the default folder (the first site does that, as before).
- Checks for a new root (`site::root::check`): absolute, no `..`, not a drive root, not a file, none of Nginx's bad characters (`place::BAD_PATH_CHARS`), not in or around a stack/config/data folder (`place::protected`), not inside a site's folder. Stored with forward slashes, trailing slash trimmed.

### Done

- `wsv-core/src/config.rs`: `Origin` (default / env_file / environment), `Config::document_root_origin`, `Config::env_path`, `DOCUMENT_ROOT_VAR`, `Config::default_document_root()`, `set_env_line` (replace the first line in place, drop duplicates, keep comments and CRLF) and `write_env_var` (temp file + rename); `.env` values are quoted so `parse_env_file` reads them back unchanged. Tests.
- `wsv-core/src/site/root.rs` (new): `info`, `check`, `check_changeable`, `set`, `notes`, with `RootInfo`/`RootChange` (serialized for `--json`). Tests in a temp sandbox.
- `wsv-cli`: `wsv config document-root [<folder> | --reset]` (`--json`: `document_root`, `change`), help text, a "Document root (where sites go)" entry in the interactive menu (show, then choose another folder / back to the default; the menu reloads its config afterwards).
- `wsv-gui`: `Core` keeps its config in `RwLock<Arc<Config>>` and reloads it after a change (running jobs keep theirs); `Backend::document_root` / `set_document_root`; the Settings page's Locations card shows Document root under a hairline with a caption (where it comes from, "Sites already made stay where they are", missing-folder note), **Change…** (Windows folder picker → a job), **Use default** (only when set in `.env`) and **Show**; the card reloads after every job. New icon `icons::EDIT`. Headless test `settings_change_the_document_root`.
- `README.md`, `AGENTS.md`, `.env.example`: the new command and the Settings row.
- Reinstalled the global `wsv` and `wsv-gui` (user approved), relaunched `wsv-gui`.

### Verified

- fmt, clippy `-D warnings` (Windows workspace, Linux, aarch64- and x86_64-apple-darwin), `cargo test --workspace` (155 core, 28 GUI), Linux musl tests in WSL (150 core, 8 CLI).
- Real CLI runs with a scratch `WSV_DATA_DIR`: show (default), set to a path with a space and a trailing slash (folder made, `.env` line quoted), show (`set in …/.env`), same again (unchanged), relative / data-folder / drive-root rejected with `fix:` lines, `--json`, `DOCUMENT_ROOT` in the environment → refused and shown as locked, `--reset` → `.env` empty again.
- The real window, maximized 1920 wide (PrintWindow capture): the Document root row with caption, Change… and Show; no Use default on the default. The picker itself wasn't driven (modal system dialog; it would also change the live `.env`).
- `scripts/bench.ps1`: `stack status` 30.9 ms, `--version` 15.4 ms.

### Still to do

- Nothing for this feature. Possible follow-up if the user wants it: offer to move unrecorded folders, or to record them, when the root changes.

### Notes

- A capture helper for the real window (find the `NshWindow` of `wsv-gui` by class, `ShowWindow(3)`, invoke AutomationIds, `PrintWindow(…, 2)`) is easy to rebuild; `MainWindowHandle` is 0 while the app sits in the tray, so look the window up with `EnumWindows`.
