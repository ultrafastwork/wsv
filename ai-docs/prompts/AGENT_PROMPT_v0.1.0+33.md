# Agent Prompt

## Instructions for Next AI Agent

> [!IMPORTANT]
> Read `AGENTS.md` first. It contains the global project rules and conventions, including the Rust rules.

> [!IMPORTANT]
> Always use PowerShell 7 (`pwsh`), never Windows PowerShell (`powershell.exe`), both in code and in commands.

> [!IMPORTANT]
> Keep every stack (Nginx, PHP, MySQL 8) on its newest version, and keep all packages and crates on their latest versions, including major updates.

### Task: Rewrite WSV in Rust (CLI + GUI): Phase 2

WSV is being rewritten from Node.js to **Rust**, as a Cargo workspace with a shared core (`wsv-core`), a CLI (`wsv-cli`) and an NSH-based GUI (`wsv-gui`).
The top priorities are reliably managing Nginx, PHP and MySQL (and later more services), and **performance**.
Phases 0 and 1 are done: `stack status/start/stop/restart` work in Rust.

1. Read the full plan: **`ai-docs/plans/RUST_REWRITE_PLAN.md`**. It has the decisions already made, the directory layout, the live-stack safety rules, the feature parity checklist, the CLI and performance requirements, the quality gates and the phases.
2. Read the latest progress handoff (`ai-docs/progress-handoffs/`, the highest-numbered archive) to see where the last session stopped, including its open points.
3. Do **Phase 2: `stack install/list/use`**. Port `src/commands/stack/install.js`, `list.js`, `use.js`, `src/utils/archive-util.js` and `stack-version-util.js` into `wsv-core` (`install.rs`, `versions.rs`), using the existing `catalog.rs`/`version.rs`. Use `ureq` 3, `sha2`, `zip` and `indicatif`, checking each crate's latest version first. `stack list` has a < 20 ms budget.
4. Treat the existing Node code (`index.js`, `src/`) as the reference behavior. Read the matching Node file before porting a feature. Do not modify the Node code until Phase 6.
5. Work only in `C:\tools\wsv`. Test **every** install and `use` in `C:\tools\wsv-sandbox\` with the env-var path overrides (`NGINX_PATH`, `PHP_PATH`, `MYSQL_PATH`, `*_CONFIG_PATH`, `WSV_DATA_DIR`). Never overwrite or delete the real stack under `C:/tools/{nginx,php,mysql}`, `C:/ProgramData/*` or `C:/www` without asking the user. Leave services in the state you found them; if you start or stop PHP with the Rust `wsv`, hand it back to the Node watchdog at the end (`node index.js stack start php`).
6. Pass every quality gate (`cargo fmt --check`, `clippy -D warnings`, `cargo test`, the Linux `cargo check`, real command runs, `pwsh scripts/bench.ps1`) before you call the phase done.
7. Tick the finished items and phases in `RUST_REWRITE_PLAN.md`. Then follow `AGENTS.md`: update, archive and renew the handoff and prompt, update `README.md`, commit and push. Keep this prompt pointing to the plan, with the next phase as the task.
