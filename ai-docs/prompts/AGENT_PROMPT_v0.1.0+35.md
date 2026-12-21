# Agent Prompt

## Instructions for Next AI Agent

> [!IMPORTANT]
> Read `AGENTS.md` first. It contains the global project rules and conventions, including the Rust rules.

> [!IMPORTANT]
> Always use PowerShell 7 (`pwsh`), never Windows PowerShell (`powershell.exe`), both in code and in commands.

> [!IMPORTANT]
> Keep every stack (Nginx, PHP, MySQL 8) on its newest version, and keep all packages and crates on their latest versions, including major updates.

### Task: Rewrite WSV in Rust (CLI + GUI): Phase 4

WSV is being rewritten from Node.js to **Rust**, as a Cargo workspace with a shared core (`wsv-core`), a CLI (`wsv-cli`) and an NSH-based GUI (`wsv-gui`).
The top priorities are reliably managing Nginx, PHP and MySQL (and later more services), and **performance**.
Phases 0–3 are done: `stack status/start/stop/restart/install/list/use`, `site list/info/create/delete`, `config mysql-password`, hosts editing with UAC, the keyring and the interactive menu work in Rust.

1. Read the full plan: **`ai-docs/plans/RUST_REWRITE_PLAN.md`**. It has the decisions already made, the directory layout, the live-stack safety rules, the feature parity checklist, the CLI and performance requirements, the quality gates and the phases.
2. Read the latest progress handoff (`ai-docs/progress-handoffs/`, the highest-numbered archive) to see where the last session stopped, including the bugs it fixed, what it could not test live, and its sandbox notes.
3. Do **Phase 4: parity sign-off.** Go through the feature parity checklist command by command, comparing the Rust `wsv` with `node index.js` (output, exit codes, files written, edge cases), on the real stack where the rules allow it and in the sandbox otherwise. Fix the gaps in Rust. Work through the known items listed under Phase 4 in the plan. The UAC prompt, the clipboard choice and the interactive menu were already confirmed with the user. Whenever something needs the user (a click, a prompt, a manual check), ask in a chat confirmation dialog: say exactly what to do as ONE line to run (e.g. `C:\tools\wsv-sandbox\sandbox-env.ps1 site list`, which runs the release `wsv` against the sandbox), and ask whether it is done and how it went.
4. Treat the existing Node code (`index.js`, `src/`) as the reference behavior. Do not modify the Node code until Phase 6. Where Rust deliberately differs (see the plan), document it instead of copying Node's bug.
5. Work only in `C:\tools\wsv`. Test every `install`, `use`, `site create` and `site delete` in `C:\tools\wsv-sandbox\` with the env-var overrides (`NGINX_PATH`, `PHP_PATH`, `MYSQL_PATH`, `*_CONFIG_PATH`, `DOCUMENT_ROOT`, `WSV_DATA_DIR`, `WSV_HOSTS_FILE=C:\tools\wsv-sandbox\etc\hosts`, `WSV_CREDENTIAL_TARGET=wsv:sandbox-test`). The sandbox holds Nginx 1.31.8, PHP 8.6.0/8.4.28 and MySQL 8.4.13 on port 3307 (root, empty password); it can't run Nginx or PHP while the real ones hold ports 80 and 9000–9003. Never overwrite or delete the real stack under `C:/tools/{nginx,php,mysql}`, `C:/ProgramData/*`, `C:/www`, the real hosts entries or the real `wsv:mysql-root` credential without asking the user. Leave services in the state you found them; if you start or stop PHP with the Rust `wsv`, hand it back to the Node watchdog at the end (`node index.js stack start php`).
6. Pass every quality gate (`cargo fmt --check`, `clippy -D warnings`, `cargo test`, the Linux `cargo check`, real command runs, `pwsh scripts/bench.ps1`) before you call the phase done.
7. Tick the finished items and phases in `RUST_REWRITE_PLAN.md`. Then follow `AGENTS.md`: update, archive and renew the handoff and prompt, update `README.md`, commit and push. Keep this prompt pointing to the plan, with the next phase as the task.
