# Progress Handoff

## Current Session: WP Studio parity, group 2: per-site records, site folder anywhere, custom domain (done)

Group 2 of the WP Studio parity task (`AGENT_PROMPT.md`), in the CLI and the GUI alike. The user approved the design in one dialog, choosing the recommended option each time:

- Records in `WSV_DATA_DIR/sites/<slug>.json`; `--path` must be a missing or empty folder; `--domain` any valid host name with a dot; old sites keep working without migration.
- Deleting a site whose folder the user picked (it existed, empty): **empty it, keep the folder**.
- Record-less sites (folders in the document root): **delete as today** (the confirmation shows the path; `-y` skips it).
- GUI folder row: **editable field + "Change…"** (native folder picker).

### Decisions

- **Record** (`site/record.rs`): `{schema: 1, name, title?, path, domain, created (ISO UTC), folder: "created" | "existing"}`, written to a `.json.tmp` and then renamed. It is written **right after the folder is made**, so an interrupted run can still be deleted (rollback removes it). A record from a newer wsv (`schema > 1`), one naming another site, or one with a relative path or bad domain is refused. `record::all` returns the readable records plus a message per broken file (`SiteList.problems`; the CLI prints them as warnings).
- **Placement** (`site/place.rs`): `check_name` (no record, no `<docroot>/<name>` folder), `check_path`, `check_domain`; `check_placement` returns each result on its own (the GUI shows each under its field), and `placement` returns the first error. `preflight_create(cfg, name, path, domain) -> Placement` adds the MySQL check.
  - Folder: made absolute (`std::path::absolute`), no `..`; refuses `" $ ; { }` and line breaks (Nginx syntax and variables), drive or filesystem roots, the document root or anything holding it, anything in or around a stack folder, a stack config folder or the data folder, and anything in or around another site's folder (records + document-root folders). It must be missing (→ `Created`; parents are created) or an empty folder (→ `Existing`).
  - Domain: `validate_domain` trims, lowercases and drops a trailing dot. It needs a dot; labels are 1–63 characters of `[a-z0-9-]` with no leading or trailing hyphen; at most 253 in all. Refused: an all-digit last label (an IP address), `localhost`, and a domain another site uses (compared case-insensitively). The **default stays `<name>.local` unchanged** (case and `_` too, e.g. `My_Blog.local`), so older sites keep theirs. Stored domains get a looser check (`check_domain_syntax`, which allows `_`). The CLI and GUI pass a domain or path **only when it differs from the default**.
- `site::host`/`site::url` are gone; use `default_domain(name)` and `site_url(domain)`.
- **Nginx**: `ServerBlock` takes `server_name` and `root` (the full folder) instead of `document_root` + name. A default site's block is byte-identical to before (the Node-match test still passes). The config stays at `sites/<name>/<name>.conf`.
- **list**: records first, then document-root folders without a record (deduplicated by name or path). `SiteSummary` gains `domain`, `folder` (`null` without a record) and `exists`. **info**: `domain`, `title`, `folder`, `record` (the file) and `exists`; `created` comes from the record (`fsutil::parse_utc`); a recorded site whose folder is gone still has info.
- **delete**: `DeletePlan` gains `recorded` and `keep_folder`; `host` is the record's domain. A record whose path fails `check_folder_location` makes `delete_plan` refuse (a hand-edited record can't make wsv delete a protected folder). `keep_folder` → `fsutil::remove_contents`. The record is removed **last, and only if the folder step worked** (otherwise it is kept so a rerun can finish); `DeleteReport.record_removed`.
- CLI: `--path <DIR>` and `--domain <HOST>`. Interactively (no flags, no `-y`), it shows the defaults and asks once "Change the folder or domain?" (default No), then re-asks each until the full check passes. `site list` shows the folder when it is outside the document root (always with `-v`) and marks a missing folder. `site info` gains Title, a Path note ("your folder: kept when the site is deleted") and Record. `SiteCommand::Create` is boxed (clippy `large_enum_variant`).
- GUI: `Backend::check_site(name, path, domain) -> SiteCheck` (quick, no MySQL), run by an effect as the name, folder or domain changes; a late answer for older input is dropped. Folder row (Site column, after PHP file access): a field that follows `<root>/<slug>` until edited, plus **Change…** (`pick_paths(OpenDialog::folders())`; the start folder must use backslashes: the shell silently ignores `C:/…`). **Advanced** toggle (ghost button with a chevron, `ml(-12)` so the glyph lines up with the labels) → Domain field ("Empty: <name>.local"). Create is disabled while any check fails. In the summary, the Folder cell takes a full row (`col_span_full`), and Address/Hosts use the domain. Site rows show the URL and the folder (or "folder missing"); the delete confirmation says "empties the folder (kept: it existed before the site)" when it applies; the hosts checkbox names the domain.

### Done

- `wsv-core`: `site/record.rs`, `site/place.rs` (new); `site/mod.rs` (list/info/create/delete on records; `CreateOptions.{path, domain}`; `CreateReport.{domain, folder, record}`); `service/nginx_conf.rs`, `service/nginx.rs` (`create_site_config(site, root, domain, wordpress)`); `fsutil::{remove_contents, is_empty_dir, same_or_inside, parse_utc}`.
- `wsv-cli`: `cli.rs` (flags, boxed create args), `site.rs` (placement prompts, list/info/plan output), `menu.rs`.
- `wsv-gui`: `backend.rs` (`SiteCheck`, `check_site`, `NewSite.{path, domain}`), `model.rs` (`Site.{domain, keeps_folder, missing}`), `pages/sites.rs`, `ui/controls.rs` (chevron icons), `tests/app.rs` (fake `check_site`, a second fake site `shop` at `shop.test` in `D:/Projects/shop`, 3 new tests; the older tests now use `store`).
- README: `--path`/`--domain`, records, what delete keeps; the GUI's Folder/Change…/Advanced.
- Global `wsv` and `wsv-gui` reinstalled (PHP stopped and started again with the global `wsv` around it).

### Verified

- `cargo fmt --check`; clippy `-D warnings` for Windows, `x86_64-unknown-linux-gnu`, `aarch64-apple-darwin`, `x86_64-apple-darwin`; `cargo test --workspace`: core 118 (+4: records, placement, domains, `parse_utc`; the list test covers records), CLI 6, GUI 12 unit + 15 headless (+3). Core tests in WSL (musl): 114 passed.
- Sandbox (live Nginx/PHP stopped meanwhile, restored after; sandbox MySQL on 3307):
  - `site create "Path Test" --path …\elsewhere\path-test --domain Path-Test.TEST --file-access site -y` → served at `path-test.test` from that folder (`root`/`server_name` in the block, record, hosts line, `.user.ini` with that folder); WordPress home URL `http://path-test.test`; logged in to wp-admin with the generated password (dashboard 200).
  - An existing empty folder (`mine`, `--domain mine.test`) → WordPress installed into it; `site delete` emptied it and kept it. Default `plain` → `www/plain`, `plain.local`, the same block as before. A record-less `www/legacy` folder is listed and has info ("Record: none").
  - Errors before anything is created: a folder that isn't empty, a domain without a dot, an IP address, a taken domain (other case), a folder inside another site's, the data folder, the document root, `D:\`, `$` in the path, a name that has a record; `--json` carries them.
  - Interrupted creates (see Notes) left records, and `site delete` cleaned them up (folder emptied or removed, DB dropped, record removed).
- Real window (release build, sandbox env, UI Automation + `PrintWindow`): 1920×1032, 1150 and 800 px with Advanced open, errors under the Folder and Domain fields, Create disabled. The native picker opens at the folder in the field; a folder picked through it fills the field ("An empty folder of yours…"). A GUI create at `picked.test` in the picked folder was served and recorded; the GUI delete emptied and kept that folder.
- `scripts/bench.ps1 -Installed`: `stack status` ~27 ms, `stack list` ~11 ms, `site list` ~9 ms (same as before). Release `wsv.exe` 4.96 MB, `wsv-gui.exe` 11.97 MB.

### Still to do

- Groups 3–5 (HTTPS, "Start from", PHP per site): see `AGENT_PROMPT.md`.

### Notes

- **PowerShell pitfalls in testing**: `… | Select-Object -First N` on a native command doesn't kill it. The process keeps running unseen, so two "interrupted" creates actually finished in the background, one after its site was deleted (it left a stray `mine.local` hosts line, removed by hand). Capture output into a variable instead. `sandbox-env.ps1` sets `$env:` for the whole process, even when called with `&`: a nested `pwsh` (or a later `wsv` in the same call) then targets the sandbox. Clear the variables before touching the live stack.
- The GUI helper (in the session scratchpad, gone after it): UI Automation does **not** list the shell's folder dialog. Find it with `EnumWindows` (class `#32770`, same PID), then `WM_SETTEXT` to the child `Edit` with control id 1152 and `BM_CLICK` on the `Button` with id 1. `Add-Type` C# can't use `System.Drawing` in pwsh 7 (split assemblies), so `PrintWindow` goes into a GDI `HBITMAP` and is saved with `[System.Drawing.Image]::FromHbitmap`.
- The live `C:/www` has no sites, so no live records exist yet.
