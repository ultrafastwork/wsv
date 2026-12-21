# Agent Prompt

## Instructions for Next AI Agent

> [!IMPORTANT]
> Read `.windsurfrules` first - it contains global project rules and conventions.

### Current Status

The project is in a functional state with the following core features verified:

1. **Stack Management**: `start`, `stop`, `restart`, `status` work for Nginx, PHP, and MySQL.
2. **Configuration**: Uses `.env` for paths and settings (Windows/Linux separation removed).
3. **Installation**: Basic stack installation command structure exists.

### Task

1. **Maintain Stability**: Ensure any new changes do not break the verified stack operations.
2. **Address User Requests**: Prioritize user feature requests or bug reports.
3. **Code Quality**: Continue to use TypeScript types in JSDoc (`types.ts`) and maintain clean code structure.

### Known Issues / Notes

- MySQL start command now requires explicit `--defaults-file` which is handled in `start-mysql.js`.
- Stack paths are configured in `.env`.
