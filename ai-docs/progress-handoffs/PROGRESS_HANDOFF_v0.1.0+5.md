# Progress Handoff

## Previous Session: December 15, 2025

### Summary

- Implemented interactive menu for `wsv` command when run without arguments
- Menu uses `@clack/prompts` select component with all stack operations
- All CLI commands tested and verified working

### Current State

- `wsv` without arguments shows interactive menu with options:
  - Check status (all/select service)
  - Start services (all/select)
  - Stop services (all/select)
  - Restart service (select)
  - Exit
- All CLI commands work correctly (`wsv stack status/start/stop/restart`)
- No terminal windows appear when starting services
- PHP auto-restart watchdog still functional

### Key Files

- `index.js` - Main CLI entry point with interactive menu (`showInteractiveMenu()`)
- `src/utils/run-hidden.vbs` - VBScript wrapper for hidden process spawning
- `src/utils/php-watchdog.js` - Monitors PHP and auto-restarts on crash
