# Agent Prompt

## Instructions for Next AI Agent

> [!IMPORTANT]
> Read `AGENTS.md` first. It contains the global project rules and conventions.

> [!IMPORTANT]
> Always use PowerShell 7 (`pwsh`), never Windows PowerShell (`powershell.exe`), both in code and in commands.

> [!IMPORTANT]
> Keep every stack (Nginx, PHP, MySQL 8, Redis, Valkey, Mailpit) on its newest version, and keep all crates on their latest versions, including major updates.

> [!IMPORTANT]
> **Waiting for user's instruction.** Ask the user what to do next. WP Studio parity for site creation is complete (groups 1–5; PHP version per site in `PROGRESS_HANDOFF_v0.1.0+51.md`), the GUI uses the "ink" theme (`+52`), `.wpress` backups are a **Start from** source (`+53`), and the last session finished **Phase 8, the supervisor `wsvd`** (`+54`; `wsv-core/src/supervisor/`, `settings.rs`, `wsv supervisor …`, the GUI's new **Settings** page; design: clients act, wsvd keeps; opt-in auto-start). The last session (`+55`) added **Valkey** as an optional stack (drop-in for Redis on port 6379; Redis `yields_to` Valkey on start-all) and embedded the **wsv icon** and version info in both executables (`assets/`). The latest session (`+56`) made the **document root editable**: `wsv config document-root [<folder>|--reset]` and the Settings page's **Change…** / **Use default** write `DOCUMENT_ROOT` to wsv's `.env` (`wsv-core/src/site/root.rs`; the GUI's `Core` reloads its config after a change). Every phase but the deferred 7c is now done. Candidates to offer, none started: a tray notification when wsvd restarts or gives up on a service; bzip2-compressed or password-encrypted `.wpress` backups (refused now) if the user needs them; making the Dashboard summary a page header (ink-theme polish from `+52`). Phase 7c (GUI on Linux/macOS) is **intentionally on hold**: the user only uses a Windows laptop now, so `wsv-gui` stays Windows-only; don't start 7c unless the user asks. The user has no Mac: macOS is tested on GitHub's macOS runners (`.github/workflows/macos.yml`; check runs with `gh run list --workflow macos.yml`; the repo is private, so macOS minutes count 10x, so don't push needlessly).

> [!IMPORTANT]
> Check memory first: `Get-CimInstance Win32_PageFileUsage` must list `D:\pagefile.sys`. Windows has skipped it at boot; if it is missing, ask the user before adding it live (see the "Build output lives on D:" rule in `AGENTS.md`).

> [!NOTE]
> One unexplained `wsv-gui` crash (a Rust panic during a GUI site create, not reproduced since) is described in the `+51` handoff's notes. `wsv-gui` now logs panics to `%LOCALAPPDATA%\wsv\logs\wsv-gui-crash.log`: if the user reports the app closing, read that file first.

WSV is a Rust Cargo workspace: a shared core (`wsv-core`), the CLI (`wsv-cli`, binary `wsv`) and the NSH desktop app (`wsv-gui`).
The top priorities are reliably managing the services, and **performance**.
Phases 0–6, 7a, 7b-1 (Linux), 7b-2 (macOS, verified in CI) and 8 (the supervisor `wsvd`: keeps started services running, pushes status to the GUI; off until the user enables auto-start) are done, and site creation is on par with WP Studio's "Add site" dialog (groups 1–5: names, WordPress version, file access, folder and domain, HTTPS with a local CA, Start from a folder, a backup or a `.wpress`, PHP version per site). The GUI style is "ink" (option D, chosen 2026-11-27, see `PROGRESS_HANDOFF_v0.1.0+52.md`): near-black neutral surfaces with 1px hairlines, one violet accent, no shadows, the purple → pink gradient only on the brand mark; build from the tokens in `ui/theme.rs`; the Sites page's create form has two columns (Site | WordPress) whose rows line up, then the "What gets created" strip. The user's screen is 1920×1080: check GUI layouts maximized (1920×1032) yourself, as well as narrow ones (1150, 800 px), and refine until they look good. Services are data-driven (`wsv-core/src/service/def.rs`); PHP runs one pool per pinned PHP version besides the default one (`service/php_pool.rs`). Redis, Valkey and Mailpit are optional services (Redis and Valkey share port 6379). The CLI runs on Windows, Linux and macOS; the GUI is Windows-only on purpose. The global `wsv`/`wsv-gui` in `%USERPROFILE%\.cargo\bin` include groups 1–5, `.wpress`, wsvd, Valkey and the icon. Anything that starts, stops or restarts a service goes through `supervisor::control`; anything else that takes one down for a while holds it (`supervisor::hold`). A sandbox wsvd has its own pipe (per data folder): stop it at the end.

When the user gives a task:

1. Read the full plan: **`ai-docs/plans/RUST_REWRITE_PLAN.md`** (decisions already made, layout, live-stack safety rules, quality gates, phases).
2. Read the latest progress handoff (`ai-docs/progress-handoffs/`, the highest-numbered archive), especially its notes.
3. Keep the macOS workflow green and clippy green for `aarch64-apple-darwin` and `x86_64-apple-darwin`.
4. For a change in how services run, or anything with several reasonable designs, propose the design once in a chat confirmation dialog with your recommendation first, then work autonomously to the end. Whenever something needs the user (a click, a visual check), say exactly what to do as ONE line to run, and ask whether it is done and how it went.
5. Work only in `C:\tools\wsv`. Test every `install`, `use`, `site create` and `site delete` in `C:\tools\wsv-sandbox\` with the env-var overrides (`C:\tools\wsv-sandbox\sandbox-env.ps1` sets them for the whole process even when called with `&`; clear them before touching the live stack in the same shell). Sandbox Nginx and PHP share ports 80 and 9000 with the live ones: stop the live Nginx and PHP with the global `wsv` first, and start them again at the end. Never overwrite or delete the real stack under `C:/tools/{nginx,php,mysql}`, `C:/ProgramData/*`, `C:/www`, the real hosts entries or the real `wsv:mysql-root` credential without asking the user. Leave services in the state you found them. The trust store has no sandbox: untrust a sandbox CA at the end (`config ca --untrust` with the sandbox environment).
6. Reinstall the global binaries at the end of a task (`cargo install --path crates/<crate> --locked --target-dir D:/cargo-target`); close `wsv-gui` first, and stop PHP with the global `wsv` before replacing it, then start it again.
7. Build output lives on D: (`D:/cargo-target`). If a build fails with "paging file too small", use `-j 4`. Tell the user how much space is free, and ask before deleting anything of theirs.
8. Pass every quality gate (`cargo fmt --check`, `clippy -D warnings` for Windows, Linux and macOS targets, `cargo test`, the Linux tests in WSL, real runs, `pwsh scripts/bench.ps1 -Installed`; the CLI must stay as fast as now) before calling a task done.
9. Afterwards follow `AGENTS.md`: update, archive and renew the handoff and prompt, update `README.md`, commit and push.
