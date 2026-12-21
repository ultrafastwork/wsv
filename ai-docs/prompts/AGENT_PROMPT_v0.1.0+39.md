# Agent Prompt

## Instructions for Next AI Agent

> [!IMPORTANT]
> Read `AGENTS.md` first. It contains the global project rules and conventions.

> [!IMPORTANT]
> Always use PowerShell 7 (`pwsh`), never Windows PowerShell (`powershell.exe`), both in code and in commands.

> [!IMPORTANT]
> Keep every stack (Nginx, PHP, MySQL 8, Redis, Mailpit) on its newest version, and keep all crates on their latest versions, including major updates.

### Task: WSV in Rust: Phase 7b (cross-platform)

WSV is a Rust Cargo workspace: a shared core (`wsv-core`), the CLI (`wsv-cli`, binary `wsv`) and the NSH desktop app (`wsv-gui`).
The top priorities are reliably managing the services, and **performance**.
Phases 0–6 and 7a are done. Services are data-driven (`wsv-core/src/service/def.rs`). Redis and Mailpit are optional services on Windows. The global `wsv`/`wsv-gui` in `%USERPROFILE%\.cargo\bin` are the 7a build.

1. Read the full plan: **`ai-docs/plans/RUST_REWRITE_PLAN.md`**. It has the decisions already made, the layout, the live-stack safety rules, the quality gates and the phases (7b is written up under Phase 7).
2. Read the latest progress handoff (`ai-docs/progress-handoffs/`, the highest-numbered archive) to see where the last session stopped, especially its disk and memory notes.
3. Do **Phase 7b: Cross-platform.** This covers:
   - `platform/macos.rs` and `platform/linux.rs`.
   - A rustls crypto provider for macOS/Linux. The Linux `cargo check` runs from Windows, so mind C toolchains.
   - Catalog schema v2: releases per OS and CPU, plus "use the system install".
   - Sources for macOS/Linux: PHP from static-php-cli builds, MySQL from the official tarballs, Nginx from the package manager or a static build, and the official Redis/Mailpit builds.

   Before writing code, propose the design to the user in a chat confirmation dialog (catalog v2 shape, crypto provider, what can only be compile-checked here), and split further if it is too large. Whenever something needs the user (a click, a visual check, a test on a Mac or Linux machine), say exactly what to do as ONE line to run, and ask whether it is done and how it went.
4. Work only in `C:\tools\wsv`. Test every `install`, `use`, `site create` and `site delete` in `C:\tools\wsv-sandbox\` with the env-var overrides (`C:\tools\wsv-sandbox\sandbox-env.ps1` sets them, including `REDIS_PATH`/`MAILPIT_PATH`). Never overwrite or delete the real stack under `C:/tools/{nginx,php,mysql}`, `C:/ProgramData/*`, `C:/www`, the real hosts entries or the real `wsv:mysql-root` credential without asking the user. Leave services in the state you found them. The global `wsv` runs the PHP watchdog: if you test PHP with `target\release\wsv.exe`, give PHP back to the global `wsv` at the end. A nested `pwsh` inherits the sandbox variables: clear them before checking the live stack.
5. Ask the user before reinstalling the global binaries (`cargo install --path crates/<crate> --locked --target-dir target`); close `wsv-gui` first.
6. Disk space on C: is low, and the paging file grows during builds. If a build fails with "not enough space" or "paging file too small":
   - rust-analyzer locks proc-macro DLLs in `target\debug`. Build the gates with `$env:CARGO_TARGET_DIR='target\gate'; $env:CARGO_PROFILE_DEV_DEBUG='0'; $env:CARGO_INCREMENTAL='0'` and `-j 4`, then delete `target\gate` at the end.
   - Tell the user how much space is free, and ask before deleting anything of theirs.
7. Pass every quality gate (`cargo fmt --check`, `clippy -D warnings`, `cargo test`, the Linux `cargo check`, real runs, `pwsh scripts/bench.ps1 -Installed`; the CLI must stay as fast as now) before you call the phase done.
8. Tick the finished items in `RUST_REWRITE_PLAN.md`. Then follow `AGENTS.md`: update, archive and renew the handoff and prompt, update `README.md`, commit and push. Keep this prompt pointing to the plan, with the next unfinished phase (or part) as the task.
