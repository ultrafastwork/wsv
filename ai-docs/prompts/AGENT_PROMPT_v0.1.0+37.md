# Agent Prompt

## Instructions for Next AI Agent

> [!IMPORTANT]
> Read `AGENTS.md` first. It contains the global project rules and conventions, including the Rust rules.

> [!IMPORTANT]
> Always use PowerShell 7 (`pwsh`), never Windows PowerShell (`powershell.exe`), both in code and in commands.

> [!IMPORTANT]
> Keep every stack (Nginx, PHP, MySQL 8) on its newest version, and keep all packages and crates on their latest versions, including major updates.

### Task: Rewrite WSV in Rust (CLI + GUI): Phase 6

WSV is being rewritten from Node.js to **Rust**, as a Cargo workspace with a shared core (`wsv-core`), a CLI (`wsv-cli`) and an NSH-based GUI (`wsv-gui`).
The top priorities are reliably managing Nginx, PHP and MySQL (and later more services), and **performance**.
Phases 0–5 are done: the Rust CLI has feature parity with Node (signed off in Phase 4), and the desktop app `wsv-gui` (Phase 5) has the dashboard, logs, version install/switch, sites and the tray icon, on `wsv-core` only.

1. Read the full plan: **`ai-docs/plans/RUST_REWRITE_PLAN.md`**. It has the decisions already made, the directory layout, the live-stack safety rules, the deliberate differences from Node, the transition caveat about the two PHP watchdogs, the quality gates and the phases.
2. Read the latest progress handoff (`ai-docs/progress-handoffs/`, the highest-numbered archive) to see where the last session stopped.
3. Do **Phase 6: Cutover.** Ask the user before each step that changes their machine or deletes code, in a chat confirmation dialog: installing the Rust `wsv` globally (`cargo install --path crates/wsv-cli`, and decide with the user how `wsv-gui` is installed), removing the pnpm link, and deleting the Node code (`index.js`, `src/`, `package.json`, `pnpm-*`, `tsconfig.json`, `types.ts`). Move the catalog to `catalog/stacks.json` (the core embeds `src/stacks.json` today). Before removing Node, hand PHP over to the Rust watchdog for good (Rust `wsv stack stop php` and `start php` once Node's watchdog is gone). Update `AGENTS.md` (drop the Node, pnpm and clack rules and the transition notes, but keep the archive and version-naming rules working without `package.json`) and `README.md` (Rust only). Whenever something needs the user (a click, a visual check), say exactly what to do as ONE line to run, and ask whether it is done and how it went.
4. Work only in `C:\tools\wsv`. Test every `install`, `use`, `site create` and `site delete` in `C:\tools\wsv-sandbox\` with the env-var overrides (`C:\tools\wsv-sandbox\sandbox-env.ps1` sets them). Never overwrite or delete the real stack under `C:/tools/{nginx,php,mysql}`, `C:/ProgramData/*`, `C:/www`, the real hosts entries or the real `wsv:mysql-root` credential without asking the user. Leave services in the state you found them.
5. Disk space on C: is low. If a build fails with "not enough space", `cargo clean --profile dev` is safe; tell the user how much is free.
6. Pass every quality gate (`cargo fmt --check`, `clippy -D warnings`, `cargo test`, the Linux `cargo check`, real runs, `pwsh scripts/bench.ps1`; the CLI must stay as fast as now) before you call the phase done.
7. Tick the finished items and phases in `RUST_REWRITE_PLAN.md`. Then follow `AGENTS.md`: update, archive and renew the handoff and prompt, update `README.md`, commit and push. Keep this prompt pointing to the plan, with the next phase as the task.
