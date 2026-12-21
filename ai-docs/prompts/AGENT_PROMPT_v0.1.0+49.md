# Agent Prompt

## Instructions for Next AI Agent

> [!IMPORTANT]
> Read `AGENTS.md` first. It contains the global project rules and conventions.

> [!IMPORTANT]
> Always use PowerShell 7 (`pwsh`), never Windows PowerShell (`powershell.exe`), both in code and in commands.

> [!IMPORTANT]
> Keep every stack (Nginx, PHP, MySQL 8, Redis, Mailpit) on its newest version, and keep all crates on their latest versions, including major updates.

> [!IMPORTANT]
> **Task: finish WP Studio parity for site creation (groups 4 and 5 below), in the CLI and the GUI alike.** Phase 7c (GUI on Linux/macOS) is **intentionally on hold**: the user only uses a Windows laptop now, so `wsv-gui` stays Windows-only; don't start 7c unless the user asks. The remaining phase is the optional Phase 8 (`wsvd` supervisor): ask before starting it. The user has no Mac: macOS is tested on GitHub's macOS runners (`.github/workflows/macos.yml`, Apple silicon and Intel; check runs with `gh run list --workflow macos.yml`; the repo is private, so macOS minutes count 10x, so don't push needlessly). 7b-1 (Linux) and 7b-2 (macOS: Nginx master as root through sudo, `::1` hosts entries, MySQL 8.4.11 on Intel Macs) are done and committed; the decisions are in the plan and the handoff archives.

> [!IMPORTANT]
> Check memory first: `Get-CimInstance Win32_PageFileUsage` must list `D:\pagefile.sys`. Windows has skipped it at boot; if it is missing, ask the user before adding it live (see the "Build output lives on D:" rule in `AGENTS.md`).

### Task: WP Studio parity for site creation, groups 4 and 5

The user compared WP Studio's "Add site" dialog with wsv's site creation and wants every missing feature, with **the CLI and the GUI on par** (same options, same defaults, same core code). Done and committed:
- Group 1 (`PROGRESS_HANDOFF_v0.1.0+47.md`): free-form names → slug, `--wp-version`, `--file-access`, generated admin password, `wsv site wp-versions`.
- Group 2 (`PROGRESS_HANDOFF_v0.1.0+48.md`): per-site records (`WSV_DATA_DIR/sites/<name>.json`, `site/record.rs`: `schema`, `name`, `title`, `path`, `domain`, `created`, `folder: created|existing`), `--path` (any new or empty folder; `site/place.rs` checks), `--domain` (default `<name>.local`), delete empties-but-keeps a picked folder, GUI Folder row with a native picker (**Change…**) and an **Advanced** toggle holding Domain.
- Group 3 (`PROGRESS_HANDOFF_v0.1.0+49.md`): HTTPS. A local CA (`certs.rs`, `WSV_DATA_DIR/ca`, user-only key, trusted per OS through `platform::trust_root_cert`; `wsv config ca [--trust|--untrust]`), a certificate per site next to its Nginx block (renewed by Nginx on start/reload), `--https` on create (GUI: Advanced → HTTPS Off/On), port 80 redirects with 302, `wsv site https <name> on|off` (GUI: **Use HTTPS / Use HTTP** on each row; changes only WordPress's `siteurl`/`home`), `https` in the record (`#[serde(default)]`, `SCHEMA` still 1), 443 in status once an HTTPS site exists. Group 5 adds its `php` field the same way; raise `record::SCHEMA` only for an incompatible change (a newer schema is refused).

Do the remaining groups **in this order**, each one finished end to end (core, CLI flags + prompts + `--json`, GUI form + site rows, headless GUI tests, sandbox runs, screenshots, docs, commit) before the next:

**Group 4: "Start from"** (WP Studio: an existing WordPress folder, a blueprint, a backup or an export).
- First: an existing WordPress folder and a backup zip of files plus a `.sql` dump: copy or extract, import the SQL (temp option file + stdin; secrets never in arguments), rewrite the `DB_*` settings in `wp-config.php`, and replace the old URL with the new one **without breaking PHP-serialized data** (propose how: WP-CLI `search-replace` from the catalog with a sha256, a small bundled PHP script, or Rust code that rewrites serialized lengths). The new URL may be `https://` (an HTTPS site).
- Use the same replacement for `wsv site https <name> on|off`, so it also updates links inside posts (today it changes only `siteurl`/`home` and says so).
- WordPress Playground blueprints and `.wpress` (All-in-One WP Migration) files: propose whether and how, but don't build them unless the user agrees.

**Group 5: PHP version per site** (`--php <version>`, a GUI picker of installed PHP versions).
- Today one active `php-default` runs one FastCGI pool on ports 9000+ (`PHP_WORKERS`), behind the Nginx upstream `php_backend`, kept alive by the watchdog. Per site: one pool per PHP version in use (its own port range, upstream and watchdog, the versioned folders `stack install` already keeps; php-fpm pools on Unix), the site's server block pointing at its version's upstream, `stack status` showing each pool, start/stop handling every pool, and a way to switch an existing site (`wsv site php <name> <version>`). The default stays the active version.

How to work:
- Confirm each group's design with the user **once**, in a chat confirmation dialog, before writing its code: groups 4 and 5 change stored data (imported databases, wp-config.php) and how PHP runs. Give your recommendation first. After that, work autonomously to the end of the group, including reinstalling the global `wsv`/`wsv-gui` (close `wsv-gui` first; stop PHP with the global `wsv` before replacing it, then start it again).
- Patterns to follow: `site::slug`, `FileAccess`, `wordpress::{validate_version, resolve_version, config_define, table_prefix}`, `CreateOptions`/`CreateReport`, `place::check_placement` (one result per field, for the GUI's live checks through `Backend::check_site`), `https_plan`/`set_https` (a plan the front ends read first, then one core call; database first, undone if a later step fails), `mysql_client`'s hex variables + prepared statements, the GUI's segmented pickers (`tab`/`segmented`, testable headless; NSH's native popup menu is not), the **Advanced** section (Domain, HTTPS), `Done.keep` for notices that must stay, the site row's action group (one wrapping row of buttons).
- GUI layout: two columns (Site | WordPress) whose first rows line up, then the "What gets created" strip (Folder on a row of its own). Check it on screen at 1920×1032, 1150 and 800 px (`PrintWindow` + UI Automation by AutomationId; the `+48` handoff's notes say how to drive the native folder dialog and how to avoid two PowerShell pitfalls, the `+49` notes describe the small helper script) and refine until it looks good.
- The trust store has no sandbox: a sandbox CA lands in the user's real CurrentUser\Root. Remove it at the end (`config ca --untrust` with the sandbox environment), as group 3 did.

WSV is a Rust Cargo workspace: a shared core (`wsv-core`), the CLI (`wsv-cli`, binary `wsv`) and the NSH desktop app (`wsv-gui`).
The top priorities are reliably managing the services, and **performance**.
Phases 0–6, 7a, 7b-1 (Linux) and 7b-2 (macOS, verified in CI) are done. The GUI was redesigned (dark purple/pink gradient backdrop, solid buttons, no borders or shadows; see `PROGRESS_HANDOFF_v0.1.0+42.md`): keep that style. The Sites page's create form was then refined (two columns that use the window's width, live name check, a "What gets created" summary; see `PROGRESS_HANDOFF_v0.1.0+43.md` to `+46`; rows line up across its two columns). Site creation is being brought on par with WP Studio's "Add site" dialog, in the CLI and the GUI alike: groups 1–3 are done; groups 4 and 5 are this task. The user's screen is 1920×1080: check GUI layouts maximized (1920×1032) yourself, as well as narrow ones, and refine until they look good. Services are data-driven (`wsv-core/src/service/def.rs`). Redis and Mailpit are optional services. The CLI runs on Windows, Linux and macOS; the GUI is Windows-only on purpose (7c on hold). The global `wsv`/`wsv-gui` in `%USERPROFILE%\.cargo\bin` include groups 1–3.

1. Read the full plan: **`ai-docs/plans/RUST_REWRITE_PLAN.md`**. It has the decisions already made, the layout, the live-stack safety rules, the quality gates and the phases (7c, on hold, and the optional Phase 8 are written up there).
2. Read the latest progress handoff (`ai-docs/progress-handoffs/`, the highest-numbered archive), especially its CI and disk notes.
3. Keep the macOS workflow green and clippy green for `aarch64-apple-darwin` and `x86_64-apple-darwin`.
4. Before writing a group's code, propose its design in a chat confirmation dialog (see "How to work" above). Whenever something needs the user (a click, a visual check), say exactly what to do as ONE line to run, and ask whether it is done and how it went.
5. Work only in `C:\tools\wsv`. Test every `install`, `use`, `site create` and `site delete` in `C:\tools\wsv-sandbox\` with the env-var overrides (`C:\tools\wsv-sandbox\sandbox-env.ps1` sets them, including `REDIS_PATH`/`MAILPIT_PATH`; it sets them for the whole process even when called with `&`, so clear them before touching the live stack in the same shell). Sandbox Nginx shares port 80 with the live one: stop the live Nginx and PHP with the global `wsv` first, and start them again at the end. Never overwrite or delete the real stack under `C:/tools/{nginx,php,mysql}`, `C:/ProgramData/*`, `C:/www`, the real hosts entries or the real `wsv:mysql-root` credential without asking the user. Leave services in the state you found them. The global `wsv` runs the PHP watchdog: if you test PHP with `D:\cargo-target\release\wsv.exe`, give PHP back to the global `wsv` at the end. A nested `pwsh` inherits the sandbox variables: clear them before checking the live stack.
6. Reinstall the global binaries at the end of each group (`cargo install --path crates/<crate> --locked --target-dir D:/cargo-target`); close `wsv-gui` first.
7. Build output lives on D: (`D:/cargo-target`, set in `%USERPROFILE%\.cargo\config.toml`; see the "Build output lives on D:" rule in `AGENTS.md`). If a build fails with "paging file too small", use `-j 4`. Tell the user how much space is free, and ask before deleting anything of theirs.
8. Pass every quality gate (`cargo fmt --check`, `clippy -D warnings` for Windows, Linux and macOS targets, `cargo test`, the Linux tests in WSL, real runs, `pwsh scripts/bench.ps1 -Installed`; the CLI must stay as fast as now) before you call the phase done.
9. After each group, follow `AGENTS.md`: update, archive and renew the handoff and prompt, update `README.md`, commit and push. Keep this prompt's task pointing at the next unfinished group; when all are done, set it back to "Waiting for user's instruction".
