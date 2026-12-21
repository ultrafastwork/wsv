# Progress Handoff

## Previous Session: December 15, 2025

### Summary

- Replaced RunHiddenConsole.exe with VBScript wrapper (`run-hidden.vbs`) for truly hidden process spawning
- Implemented PHP auto-restart watchdog that monitors and restarts PHP on crash
- Fixed persistent terminal window issues for MySQL and PHP watchdog

### Current State

- All stack commands (status, start, stop, restart) work correctly
- No external dependencies required (RunHiddenConsole.exe removed)
- **No terminal windows appear** when starting services (using VBScript wrapper)
- PHP has auto-restart capability via watchdog process
- All services check if already running before starting
- Site create command not yet tested

### Key Files

- `src/utils/run-hidden.vbs` - VBScript wrapper for hidden process spawning
- `src/utils/php-watchdog.js` - Monitors PHP and auto-restarts on crash
- `src/utils/php-util.js` - Includes `isWatchdogRunning()` and `stopWatchdog()`
- `src/commands/start/start-php.js` - Uses watchdog with VBScript wrapper
- `src/commands/start/start-mysql.js` - Uses VBScript wrapper
- `src/commands/stop/stop-php.js` - Stops both watchdog and PHP
- `src/commands/stop/stop-mysql.js` - Includes waitForMySQLStop()
