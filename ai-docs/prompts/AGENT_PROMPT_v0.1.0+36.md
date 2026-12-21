# Agent Prompt

## Instructions for Next AI Agent

> [!IMPORTANT]
> Read `AGENTS.md` first. It contains the global project rules and conventions, including the Rust rules.

> [!IMPORTANT]
> Always use PowerShell 7 (`pwsh`), never Windows PowerShell (`powershell.exe`), both in code and in commands.

> [!IMPORTANT]
> Keep every stack (Nginx, PHP, MySQL 8) on its newest version, and keep all packages and crates on their latest versions, including major updates.

### Task: Rewrite WSV in Rust (CLI + GUI): Phase 5

WSV is being rewritten from Node.js to **Rust**, as a Cargo workspace with a shared core (`wsv-core`), a CLI (`wsv-cli`) and an NSH-based GUI (`wsv-gui`).
The top priorities are reliably managing Nginx, PHP and MySQL (and later more services), and **performance**.
Phases 0–4 are done: the Rust CLI has feature parity with Node (signed off in Phase 4), including `stack status/start/stop/restart/install/list/use`, `site list/info/create/delete`, `config mysql-password`, hosts editing with UAC, the keyring, Windows-service control and the interactive menu.

1. Read the full plan: **`ai-docs/plans/RUST_REWRITE_PLAN.md`**. It has the decisions already made, the directory layout, the live-stack safety rules, the deliberate differences from Node, the transition caveat about the two PHP watchdogs, the quality gates and the phases.
2. Read the latest progress handoff (`ai-docs/progress-handoffs/`, the highest-numbered archive) to see where the last session stopped.
3. Do **Phase 5: GUI (`wsv-gui`, NSH).** Before writing code, re-check NSH's status, Windows support and API (https://github.com/longbridge/nsh). If it is unusable, document why and ask the user before falling back to FerroUI, the only fallback (no webview-based frameworks such as Tauri). Build on `wsv-core` only (no GUI code in the core; no shelling out to the CLI). Features: tray icon with per-service toggles; a dashboard with live status (polled from `wsv-core`, ~1 s); start/stop/restart; a log viewer (tail nginx/php/mysql logs); version install/switch with progress; site list/create/delete; a config test button (`nginx -t`). Keep memory and idle CPU minimal and measure them. Whenever something needs the user (a click, a visual check), ask in a chat confirmation dialog: say exactly what to do as ONE line to run, and ask whether it is done and how it went.
4. Do not modify the Node code (`index.js`, `src/`) until Phase 6.
5. Work only in `C:\tools\wsv`. Test every `install`, `use`, `site create` and `site delete` in `C:\tools\wsv-sandbox\` with the env-var overrides (`NGINX_PATH`, `PHP_PATH`, `MYSQL_PATH`, `*_CONFIG_PATH`, `DOCUMENT_ROOT`, `WSV_DATA_DIR`, `WSV_HOSTS_FILE=C:\tools\wsv-sandbox\etc\hosts`, `WSV_CREDENTIAL_TARGET=wsv:sandbox-test`; `C:\tools\wsv-sandbox\sandbox-env.ps1` sets them). The sandbox holds Nginx 1.31.8, PHP 8.6.0/8.4.28 (8.4.28 active) and MySQL 8.4.13 on port 3307 (root, empty password); it can't run Nginx or PHP while the real ones hold ports 80 and 9000–9003. Never overwrite or delete the real stack under `C:/tools/{nginx,php,mysql}`, `C:/ProgramData/*`, `C:/www`, the real hosts entries or the real `wsv:mysql-root` credential without asking the user. Leave services in the state you found them; if you start or stop PHP with Rust, hand it back to the Node watchdog at the end (Rust `stack stop php`, then `node index.js stack start php`).
6. Pass every quality gate (`cargo fmt --check`, `clippy -D warnings`, `cargo test`, the Linux `cargo check`, real runs, `pwsh scripts/bench.ps1`; the CLI must stay as fast as now) before you call the phase done.
7. Tick the finished items and phases in `RUST_REWRITE_PLAN.md`. Then follow `AGENTS.md`: update, archive and renew the handoff and prompt, update `README.md`, commit and push. Keep this prompt pointing to the plan, with the next phase as the task.
