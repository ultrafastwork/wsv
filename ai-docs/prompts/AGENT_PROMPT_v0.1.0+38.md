# Agent Prompt

## Instructions for Next AI Agent

> [!IMPORTANT]
> Read `AGENTS.md` first. It contains the global project rules and conventions.

> [!IMPORTANT]
> Always use PowerShell 7 (`pwsh`), never Windows PowerShell (`powershell.exe`), both in code and in commands.

> [!IMPORTANT]
> Keep every stack (Nginx, PHP, MySQL 8) on its newest version, and keep all crates on their latest versions, including major updates.

### Task: WSV in Rust: Phase 7 (cross-platform + more services)

WSV is a Rust Cargo workspace: a shared core (`wsv-core`), the CLI (`wsv-cli`, binary `wsv`) and the NSH desktop app (`wsv-gui`).
The top priorities are reliably managing Nginx, PHP and MySQL (and more services), and **performance**.
Phases 0–6 are done: the Rust CLI and GUI are installed globally from `%USERPROFILE%\.cargo\bin` (Start Menu shortcut `wsv` for the GUI), PHP runs under the Rust watchdog, and the Node code is gone.

1. Read the full plan: **`ai-docs/plans/RUST_REWRITE_PLAN.md`**. It has the decisions already made, the layout, the live-stack safety rules, the quality gates and the phases.
2. Read the latest progress handoff (`ai-docs/progress-handoffs/`, the highest-numbered archive) to see where the last session stopped.
3. Do **Phase 7: Cross-platform + more services.** Phase 7 is large: before writing code, propose to the user, in a chat confirmation dialog, how to split it (e.g. 7a: data-driven service definitions + Redis and Mailpit on Windows; 7b: catalog schema v2 + the macOS/Linux platform modules and a rustls crypto provider), and do the part they pick. Pick the newest maintained releases for Redis (or a Windows-compatible fork) and Mailpit, with HTTPS URLs and checksums in `catalog/stacks.json`. Whenever something needs the user (a click, a visual check), say exactly what to do as ONE line to run, and ask whether it is done and how it went.
4. Work only in `C:\tools\wsv`. Test every `install`, `use`, `site create` and `site delete` in `C:\tools\wsv-sandbox\` with the env-var overrides (`C:\tools\wsv-sandbox\sandbox-env.ps1` sets them). Never overwrite or delete the real stack under `C:/tools/{nginx,php,mysql}`, `C:/ProgramData/*`, `C:/www`, the real hosts entries or the real `wsv:mysql-root` credential without asking the user. Leave services in the state you found them. The global `wsv` runs the PHP watchdog: if you test PHP with `target\release\wsv.exe`, give PHP back to the global `wsv` at the end.
5. Ask the user before reinstalling the global binaries (`cargo install --path crates/<crate> --locked --target-dir target`); close `wsv-gui` first.
6. Disk space on C: is low. If a build fails with "not enough space", `cargo clean --profile dev` is safe; tell the user how much is free.
7. Pass every quality gate (`cargo fmt --check`, `clippy -D warnings`, `cargo test`, the Linux `cargo check`, real runs, `pwsh scripts/bench.ps1`; the CLI must stay as fast as now) before you call the phase done.
8. Tick the finished items in `RUST_REWRITE_PLAN.md`. Then follow `AGENTS.md`: update, archive and renew the handoff and prompt, update `README.md`, commit and push. Keep this prompt pointing to the plan, with the next unfinished phase (or part) as the task.
