# Agent Prompt

## Instructions for Next AI Agent

> [!IMPORTANT]
> Read `AGENTS.md` first. It contains the global project rules and conventions.

> [!IMPORTANT]
> Always use PowerShell 7 (`pwsh`), never Windows PowerShell (`powershell.exe`), both in code and in commands.

> [!IMPORTANT]
> Keep every stack (Nginx, PHP, MySQL 8, Redis, Mailpit) on its newest version, and keep all crates on their latest versions, including major updates.

> [!IMPORTANT]
> **Task: finish WP Studio parity for site creation (groups 2–5 below), in the CLI and the GUI alike.** Phase 7c (GUI on Linux/macOS) is **intentionally on hold**: the user only uses a Windows laptop now, so `wsv-gui` stays Windows-only; don't start 7c unless the user asks. The remaining phase is the optional Phase 8 (`wsvd` supervisor): ask before starting it. The user has no Mac: macOS is tested on GitHub's macOS runners (`.github/workflows/macos.yml`, Apple silicon and Intel; check runs with `gh run list --workflow macos.yml`; the repo is private, so macOS minutes count 10x, so don't push needlessly). 7b-1 (Linux) and 7b-2 (macOS: Nginx master as root through sudo, `::1` hosts entries, MySQL 8.4.11 on Intel Macs) are done and committed; the decisions are in the plan and the handoff archives.

> [!IMPORTANT]
> Check memory first: `Get-CimInstance Win32_PageFileUsage` must list `D:\pagefile.sys`. Windows has skipped it at boot; if it is missing, ask the user before adding it live (see the "Build output lives on D:" rule in `AGENTS.md`).

### Task: WP Studio parity for site creation, groups 2–5

The user compared WP Studio's "Add site" dialog with wsv's site creation and wants every missing feature, with **the CLI and the GUI on par** (same options, same defaults, same core code). Group 1 is done and committed (`PROGRESS_HANDOFF_v0.1.0+47.md`: free-form names → slug, `--wp-version`, `--file-access`, generated admin password, `wsv site wp-versions`). Do the remaining groups **in this order**, each one finished end to end (core, CLI flags + prompts + `--json`, GUI form + site rows, headless GUI tests, sandbox runs, screenshots, docs, commit) before the next:

**Group 2: per-site records, site folder anywhere, custom domain** (the foundation for groups 3–5).
- Today a site is a folder in the document root, and everything else follows from its name (`site::host`, `site::url`, `cfg.site_dir`, `nginx_conf::server_block` with `root "{document_root}/{site}"` and `server_name {site}.local`). Add a record per site (e.g. `WSV_DATA_DIR/sites/<slug>.json`: name, title, path, domain, created; later https, php). `site list` = records plus record-less folders in the document root (existing sites must keep working with no migration).
- `--path <dir>` (missing or empty folder; default `<document root>/<slug>`) and `--domain <host>` (valid host name; default `<slug>.local`). They feed the Nginx server block (`root`, `server_name`), the hosts entry, the installer's `Host` header and site URL, `CreateReport`, `site info`, the `.user.ini` (open_basedir) and `site delete`.
- `site delete` must delete only what wsv created: take the path from the record; never delete a folder wsv didn't make without explicit confirmation showing the path.
- GUI: WP Studio puts the domain (and HTTPS) under an "Advanced" toggle; a folder field with a "Change…" button (a native folder picker, if NSH has one: look it up in the NSH source) for the path. Update "What gets created" and the site rows (the domain, the path).

**Group 3: HTTPS** (`--https`, the GUI's HTTPS toggle).
- A local certificate authority created once (key kept in `WSV_DATA_DIR`, readable only by the user), trusted in the user's store (Windows: CurrentUser Root, via Win32 in `platform/`; Windows shows its own confirmation once; macOS keychain / Linux trust store: design per platform, or a clear error with the fix), plus a certificate per site domain (SAN). Before adding a crate (e.g. `rcgen`), check it had a release in the last ~6 months.
- Nginx: `listen 127.0.0.1:443 ssl` (plus `[::1]` on macOS) with the site's certificate; WordPress `siteurl`/`home` on `https://`; keep the installer working (it talks to Nginx over plain HTTP with a `Host` header today). Port 443 in the Nginx `ServiceDef` and in status. Mention that Firefox uses its own certificate store.

**Group 4: "Start from"** (WP Studio: an existing WordPress folder, a blueprint, a backup or an export).
- First: an existing WordPress folder and a backup zip of files plus a `.sql` dump: copy or extract, import the SQL (temp option file + stdin; secrets never in arguments), rewrite the `DB_*` settings in `wp-config.php`, and replace the old URL with the new one **without breaking PHP-serialized data** (propose how: WP-CLI `search-replace` from the catalog with a sha256, a small bundled PHP script, or Rust code that rewrites serialized lengths).
- WordPress Playground blueprints and `.wpress` (All-in-One WP Migration) files: propose whether and how, but don't build them unless the user agrees.

**Group 5: PHP version per site** (`--php <version>`, a GUI picker of installed PHP versions).
- Today one active `php-default` runs one FastCGI pool on ports 9000+ (`PHP_WORKERS`), behind the Nginx upstream `php_backend`, kept alive by the watchdog. Per site: one pool per PHP version in use (its own port range, upstream and watchdog, the versioned folders `stack install` already keeps; php-fpm pools on Unix), the site's server block pointing at its version's upstream, `stack status` showing each pool, start/stop handling every pool, and a way to switch an existing site (`wsv site php <name> <version>`). The default stays the active version.

How to work:
- Confirm each group's design with the user **once**, in a chat confirmation dialog, before writing its code: groups 2–5 change stored data, the system trust store and how PHP runs. Give your recommendation first. After that, work autonomously to the end of the group, including reinstalling the global `wsv`/`wsv-gui` (close `wsv-gui` first; stop PHP with the global `wsv` before replacing it, then start it again).
- Group 1's patterns to follow: `site::slug`, `FileAccess`, `wordpress::{validate_version, resolve_version}`, `CreateOptions`/`CreateReport`, the GUI's segmented pickers (`tab`/`segmented`, testable headless; NSH's native popup menu is not), `Done.keep` for notices that must stay.
- GUI layout: two columns (Site | WordPress) whose rows line up, then the "What gets created" strip. Check it on screen at 1920×1032, 1150 and 800 px (`PrintWindow` + UI Automation by AutomationId; see the `+47` handoff's notes) and refine until it looks good.

WSV is a Rust Cargo workspace: a shared core (`wsv-core`), the CLI (`wsv-cli`, binary `wsv`) and the NSH desktop app (`wsv-gui`).
The top priorities are reliably managing the services, and **performance**.
Phases 0–6, 7a, 7b-1 (Linux) and 7b-2 (macOS, verified in CI) are done. The GUI was redesigned (dark purple/pink gradient backdrop, solid buttons, no borders or shadows; see `PROGRESS_HANDOFF_v0.1.0+42.md`): keep that style. The Sites page's create form was then refined (two columns that use the window's width, live name check, a "What gets created" summary; see `PROGRESS_HANDOFF_v0.1.0+43.md` to `+46`; rows line up across its two columns). Site creation is being brought on par with WP Studio's "Add site" dialog, in the CLI and the GUI alike: group 1 is done; groups 2–5 are this task. The user's screen is 1920×1080: check GUI layouts maximized (1920×1032) yourself, as well as narrow ones, and refine until they look good. Services are data-driven (`wsv-core/src/service/def.rs`). Redis and Mailpit are optional services. The CLI runs on Windows, Linux and macOS; the GUI is Windows-only on purpose (7c on hold). The global `wsv`/`wsv-gui` in `%USERPROFILE%\.cargo\bin` include group 1 (commit `5f4a619`).

1. Read the full plan: **`ai-docs/plans/RUST_REWRITE_PLAN.md`**. It has the decisions already made, the layout, the live-stack safety rules, the quality gates and the phases (7c, on hold, and the optional Phase 8 are written up there).
2. Read the latest progress handoff (`ai-docs/progress-handoffs/`, the highest-numbered archive), especially its CI and disk notes.
3. Keep the macOS workflow green and clippy green for `aarch64-apple-darwin` and `x86_64-apple-darwin`.
4. Before writing a group's code, propose its design in a chat confirmation dialog (see "How to work" above). Whenever something needs the user (a click, a visual check), say exactly what to do as ONE line to run, and ask whether it is done and how it went.
5. Work only in `C:\tools\wsv`. Test every `install`, `use`, `site create` and `site delete` in `C:\tools\wsv-sandbox\` with the env-var overrides (`C:\tools\wsv-sandbox\sandbox-env.ps1` sets them, including `REDIS_PATH`/`MAILPIT_PATH`). Never overwrite or delete the real stack under `C:/tools/{nginx,php,mysql}`, `C:/ProgramData/*`, `C:/www`, the real hosts entries or the real `wsv:mysql-root` credential without asking the user. Leave services in the state you found them. The global `wsv` runs the PHP watchdog: if you test PHP with `D:\cargo-target\release\wsv.exe`, give PHP back to the global `wsv` at the end. A nested `pwsh` inherits the sandbox variables: clear them before checking the live stack.
6. Reinstall the global binaries at the end of each group (`cargo install --path crates/<crate> --locked --target-dir D:/cargo-target`); close `wsv-gui` first.
7. Build output lives on D: (`D:/cargo-target`, set in `%USERPROFILE%\.cargo\config.toml`; see the "Build output lives on D:" rule in `AGENTS.md`). If a build fails with "paging file too small", use `-j 4`. Tell the user how much space is free, and ask before deleting anything of theirs.
8. Pass every quality gate (`cargo fmt --check`, `clippy -D warnings` for Windows, Linux and macOS targets, `cargo test`, the Linux tests in WSL, real runs, `pwsh scripts/bench.ps1 -Installed`; the CLI must stay as fast as now) before you call the phase done.
9. After each group, follow `AGENTS.md`: update, archive and renew the handoff and prompt, update `README.md`, commit and push. Keep this prompt's task pointing at the next unfinished group; when all are done, set it back to "Waiting for user's instruction".
