# Agent Prompt

## Instructions for Next AI Agent

> [!IMPORTANT]
> Read `AGENTS.md` first - it contains global project rules and conventions.

> [!IMPORTANT]
> Always use PowerShell 7 (`pwsh`), never Windows PowerShell (`powershell.exe`) — in code (use `PWSH` from `src/utils/shell-util.js`) and in commands.

> [!IMPORTANT]
> Keep every stack (Nginx, PHP, MySQL 8) on its newest version; keep npm packages on latest, including major updates. When bumping a stack version, also update its `sha256` in `src/config.js`.

### Task

Waiting for user's instruction.

If the user reports they've disabled the old `MySQL` Windows service (see PROGRESS_HANDOFF_v0.1.0+25.md "PENDING"), run `wsv stack start mysql` and verify the `multay-one` database is reachable using the stored root password (never print it).
