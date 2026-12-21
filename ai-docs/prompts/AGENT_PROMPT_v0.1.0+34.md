# Agent Prompt

## Instructions for Next AI Agent

> [!IMPORTANT]
> Read `AGENTS.md` first. It contains the global project rules and conventions, including the Rust rules.

> [!IMPORTANT]
> Always use PowerShell 7 (`pwsh`), never Windows PowerShell (`powershell.exe`), both in code and in commands.

> [!IMPORTANT]
> Keep every stack (Nginx, PHP, MySQL 8) on its newest version, and keep all packages and crates on their latest versions, including major updates.

### Task: Rewrite WSV in Rust (CLI + GUI): Phase 3

WSV is being rewritten from Node.js to **Rust**, as a Cargo workspace with a shared core (`wsv-core`), a CLI (`wsv-cli`) and an NSH-based GUI (`wsv-gui`).
The top priorities are reliably managing Nginx, PHP and MySQL (and later more services), and **performance**.
Phases 0–2 are done: `stack status/start/stop/restart/install/list/use` work in Rust.

1. Read the full plan: **`ai-docs/plans/RUST_REWRITE_PLAN.md`**. It has the decisions already made, the directory layout, the live-stack safety rules, the feature parity checklist, the CLI and performance requirements, the quality gates and the phases.
2. Read the latest progress handoff (`ai-docs/progress-handoffs/`, the highest-numbered archive) to see where the last session stopped, including its open points and sandbox notes.
3. Do **Phase 3: sites + config.** Port `site list/info/create/delete` (`src/commands/site/*`, `src/utils/wp-util.js`, `hosts-util.js`, `admin-util.js`, the site parts of `nginx-util.js` including Nginx `reload`), `config mysql-password` (`src/commands/config/*`, `credential-util.js`, replacing `src/scripts/credential-manager.ps1` with the `keyring` crate, keeping the existing `wsv:mysql-root` credential readable), and the interactive menu (`src/menus/*`, with `inquire`). Put the logic in `wsv-core` (`site/`, `hosts.rs`, `secrets.rs`) and keep the CLI thin. Use parameterized SQL, never pass secrets in child-process arguments, and ask for elevation only for the hosts file. Check each new crate's latest version and release date first.
4. Treat the existing Node code (`index.js`, `src/`) as the reference behavior. Read the matching Node file before porting a feature. Do not modify the Node code until Phase 6.
5. Work only in `C:\tools\wsv`. Test **every** `site create` and `site delete` in `C:\tools\wsv-sandbox\` with the env-var path overrides (`NGINX_PATH`, `PHP_PATH`, `MYSQL_PATH`, `*_CONFIG_PATH`, `DOCUMENT_ROOT`, `WSV_DATA_DIR`). The sandbox already holds Nginx 1.31.8, PHP 8.6.0/8.4.28 and an initialized MySQL 8.4.13 on port 3307 (root, no password); it can't run Nginx or PHP while the real ones hold ports 80 and 9000–9003. Never overwrite or delete the real stack under `C:/tools/{nginx,php,mysql}`, `C:/ProgramData/*`, `C:/www`, the real hosts entries or the real keyring credential without asking the user. Leave services in the state you found them; if you start or stop PHP with the Rust `wsv`, hand it back to the Node watchdog at the end (`node index.js stack start php`).
6. Pass every quality gate (`cargo fmt --check`, `clippy -D warnings`, `cargo test`, the Linux `cargo check`, real command runs, `pwsh scripts/bench.ps1`) before you call the phase done.
7. Tick the finished items and phases in `RUST_REWRITE_PLAN.md`. Then follow `AGENTS.md`: update, archive and renew the handoff and prompt, update `README.md`, commit and push. Keep this prompt pointing to the plan, with the next phase as the task.
