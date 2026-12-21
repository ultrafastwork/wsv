# Agent Prompt

## Instructions for Next AI Agent

> [!IMPORTANT]
> Read `AGENTS.md` first. It contains the global project rules and conventions.

> [!IMPORTANT]
> Always use PowerShell 7 (`pwsh`), never Windows PowerShell (`powershell.exe`), both in code and in commands.

> [!IMPORTANT]
> Keep every stack (Nginx, PHP, MySQL 8, Redis, Mailpit) on its newest version, and keep all crates on their latest versions, including major updates.

> [!IMPORTANT]
> **Waiting for user's instruction.** Phase 7c (GUI on Linux/macOS) is **intentionally on hold**: the user only uses a Windows laptop now, so `wsv-gui` stays Windows-only; don't start 7c unless the user asks. The remaining phase is the optional Phase 8 (`wsvd` supervisor): ask before starting it. The user has no Mac: macOS is tested on GitHub's macOS runners (`.github/workflows/macos.yml`, Apple silicon and Intel; check runs with `gh run list --workflow macos.yml`; the repo is private, so macOS minutes count 10x, so don't push needlessly). 7b-1 (Linux) and 7b-2 (macOS: Nginx master as root through sudo, `::1` hosts entries, MySQL 8.4.11 on Intel Macs) are done and committed; the decisions are in the plan and the handoff archives.

> [!IMPORTANT]
> Check memory first: `Get-CimInstance Win32_PageFileUsage` must list `D:\pagefile.sys`. Windows has skipped it at boot; if it is missing, ask the user before adding it live (see the "Build output lives on D:" rule in `AGENTS.md`).

### Task: Waiting for user's instruction

WSV is a Rust Cargo workspace: a shared core (`wsv-core`), the CLI (`wsv-cli`, binary `wsv`) and the NSH desktop app (`wsv-gui`).
The top priorities are reliably managing the services, and **performance**.
Phases 0–6, 7a, 7b-1 (Linux) and 7b-2 (macOS, verified in CI) are done. The GUI was redesigned (dark purple/pink gradient backdrop, solid buttons, no borders or shadows; see `PROGRESS_HANDOFF_v0.1.0+42.md`): keep that style. The Sites page's create form was then refined (two columns that use the window's width, live name check, a "What gets created" summary; see `PROGRESS_HANDOFF_v0.1.0+43.md` to `+46`; rows line up across its two columns). The user's screen is 1920×1080: check GUI layouts maximized (1920×1032) yourself, as well as narrow ones, and refine until they look good. Services are data-driven (`wsv-core/src/service/def.rs`). Redis and Mailpit are optional services. The CLI runs on Windows, Linux and macOS; the GUI is Windows-only on purpose (7c on hold). The global `wsv`/`wsv-gui` in `%USERPROFILE%\.cargo\bin` are the 7a build unless the user had them reinstalled.

1. Read the full plan: **`ai-docs/plans/RUST_REWRITE_PLAN.md`**. It has the decisions already made, the layout, the live-stack safety rules, the quality gates and the phases (7c, on hold, and the optional Phase 8 are written up there).
2. Read the latest progress handoff (`ai-docs/progress-handoffs/`, the highest-numbered archive), especially its CI and disk notes.
3. Keep the macOS workflow green and clippy green for `aarch64-apple-darwin` and `x86_64-apple-darwin`.
4. Ask the user what to do next (chat confirmation dialog). Before writing code, propose the design in such a dialog. Whenever something needs the user (a click, a visual check), say exactly what to do as ONE line to run, and ask whether it is done and how it went.
5. Work only in `C:\tools\wsv`. Test every `install`, `use`, `site create` and `site delete` in `C:\tools\wsv-sandbox\` with the env-var overrides (`C:\tools\wsv-sandbox\sandbox-env.ps1` sets them, including `REDIS_PATH`/`MAILPIT_PATH`). Never overwrite or delete the real stack under `C:/tools/{nginx,php,mysql}`, `C:/ProgramData/*`, `C:/www`, the real hosts entries or the real `wsv:mysql-root` credential without asking the user. Leave services in the state you found them. The global `wsv` runs the PHP watchdog: if you test PHP with `D:\cargo-target\release\wsv.exe`, give PHP back to the global `wsv` at the end. A nested `pwsh` inherits the sandbox variables: clear them before checking the live stack.
6. Ask the user before reinstalling the global binaries (`cargo install --path crates/<crate> --locked --target-dir D:/cargo-target`); close `wsv-gui` first.
7. Build output lives on D: (`D:/cargo-target`, set in `%USERPROFILE%\.cargo\config.toml`; see the "Build output lives on D:" rule in `AGENTS.md`). If a build fails with "paging file too small", use `-j 4`. Tell the user how much space is free, and ask before deleting anything of theirs.
8. Pass every quality gate (`cargo fmt --check`, `clippy -D warnings` for Windows, Linux and macOS targets, `cargo test`, the Linux tests in WSL, real runs, `pwsh scripts/bench.ps1 -Installed`; the CLI must stay as fast as now) before you call the phase done.
9. Tick the finished items in `RUST_REWRITE_PLAN.md`. Then follow `AGENTS.md`: update, archive and renew the handoff and prompt, update `README.md`, commit and push. Keep this prompt pointing to the plan, with the next unfinished phase (or part) as the task.
