# Agent Prompt

## Instructions for Next AI Agent

> [!IMPORTANT]
> Read `.windsurfrules` first - it contains global project rules and conventions.

### Task

1. **Remove `HIDDEN_CONSOLE_PATH`**: references to `HIDDEN_CONSOLE_PATH` and `extra.hiddenConsolePath` are deprecated. Remove them from `src/config.js` and any other usage in the codebase.
2. **Consolidate OS Configuration**: In `src/config.js`, remove the object separation between `windows` and `linux`. The configuration should now only export a flat structure (e.g., `config.stacks.nginx.installPath` instead of `config.stacks.nginx.installPath.windows`).
   - Values should be derived from `process.env` (via `.env` which is now supported) or fallback defaults.
   - Update all consumers of `src/config.js` (e.g., start/stop scripts) to access these properties directly.
3. **Implement Stack Installation**:
   - Check for and implement missing stack installation and configuration scripts/prompts.
   - Ensure the stack installation flow describes how to download, extract, and configure the services (Nginx, PHP, MySQL, etc.).
   - Verify that `stack` commands (if any) work effectively for installation.
4. **General**:
   - Ensure `.windsurfrules` are respected.
   - Commit changes when done.
