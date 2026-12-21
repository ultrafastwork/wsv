# Agent Prompt

## Instructions for Next AI Agent

> [!IMPORTANT]
> Read `AGENTS.md` first. It contains the global project rules and conventions.

> [!IMPORTANT]
> Always use PowerShell 7 (`pwsh`), never Windows PowerShell (`powershell.exe`), both in code and in commands.

> [!IMPORTANT]
> Keep every stack (Nginx, PHP, MySQL 8) on its newest version, and keep all packages and crates on their latest versions, including major updates.

### Task: Rewrite WSV in Rust (CLI + GUI)

WSV is being rewritten from Node.js to **Rust**, as a Cargo workspace with a shared core (`wsv-core`), a CLI (`wsv-cli`) and an NSH-based GUI (`wsv-gui`).
The top priorities are reliably managing Nginx, PHP and MySQL (and later more services), and **performance**.

1. Read the full plan: **`ai-docs/plans/RUST_REWRITE_PLAN.md`**. It has the decisions already made, the directory layout, the live-stack safety rules, the feature parity checklist, the CLI and performance requirements, the quality gates and the phases.
2. Read the latest progress handoff (`ai-docs/progress-handoffs/`, the highest-numbered archive) to see where the last session stopped.
3. Do the **next unfinished phase** in the plan. If no phase has been ticked yet, start with **Phase 0 (Scaffold)** and continue into **Phase 1** in the same session if time allows.
4. Treat the existing Node code (`index.js`, `src/`) as the reference behavior. Read the matching Node file before porting a feature. Do not modify the Node code until Phase 6.
5. Work only in `C:\tools\wsv` (new Rust code goes in `Cargo.toml`, `crates/`, `scripts/`). Use `C:\tools\wsv-sandbox\` with env-var path overrides to test anything that installs, switches versions, or creates or deletes sites. Never overwrite or delete the real stack under `C:/tools/{nginx,php,mysql}`, `C:/ProgramData/*` or `C:/www` without asking the user.
6. Pass every quality gate (`cargo fmt --check`, `clippy -D warnings`, `cargo test`, real command runs, `hyperfine` benchmarks) before you call a phase done.
7. Tick the finished items and phases in `RUST_REWRITE_PLAN.md`. Then follow `AGENTS.md`: update, archive and renew the handoff and prompt, update `README.md`, commit and push. Keep this prompt pointing to the plan, with the next phase as the task.
