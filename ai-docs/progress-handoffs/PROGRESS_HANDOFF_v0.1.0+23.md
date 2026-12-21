# Progress Handoff

## Previous Session: Verify & fix all README commands (2026-11-18)

### Summary

Audited every command in README.md, ran each against the real machine, and fixed everything that was broken or incorrect. All commands were verified end-to-end except `config mysql-password` (interactive prompt; its store/get backend was verified) and MySQL **service** start/stop with admin rights (non-admin path verified).

Verified working: `--help`, `--version`, `stack status|start|stop|restart` (nginx, php; mysql non-admin), `stack install [nginx|mysql]` (+ install-all, `--force`), `site list|info|create|delete` (full WordPress install, hosts via UAC, cleanup).

Machine notes: MySQL runs as Windows service `MySQL` from `C:\ProgramData\MySQL` with an **empty root password**. `wmic` is not available on this Windows build. A fresh, uninitialized MySQL 8.4.7 was installed at `C:\tools\mysql\mysql-default` during testing.

### Files Modified (Current Session)

- `src/utils/php-util.js` — watchdog detection via `pwsh` CIM (wmic removed from Windows)
- `src/utils/php-watchdog.js` — `PHP_FCGI_MAX_REQUESTS=0`
- `src/commands/stop/stop-php.js` — always kill php-cgi after watchdog, verify stop
- `src/commands/start/start-nginx.js` — absolute binary path, verify start, show `nginx -t` on failure
- `src/commands/stack/install.js` — create zip directory entries (nginx logs/temp), zip-slip guard, install-all when no arg, default my.ini, accurate post-install text
- `src/commands/start/start-mysql.js`, `src/commands/stop/stop-mysql.js` — Windows-service aware (`net start/stop`), use configured install path, verify start
- `src/utils/mysql-util.js` — root password via temp option file (never on command line), SQL escaping, `testConnection`, `checkExisting`, service helpers
- `src/scripts/credential-manager.ps1`, `src/utils/credential-util.js` — base64 `get` output, password via stdin, empty-password support
- `src/commands/site/site-create.js` — MySQL preflight, refuse existing DB/user, rollback on failure, `-y` auto-elevates hosts, start PHP before WP install
- `src/commands/site/site-delete.js` — no spinner over hosts prompt, `-y` auto-elevates
- `src/commands/site/site-info.js` — site name validation
- `src/utils/hosts-util.js` — `autoElevate` option, real failure reasons
- `src/utils/admin-util.js` — `runElevated` reports outcome via status file; clipboard via execFile
- `src/utils/wp-util.js` — stricter install success detection
- `src/utils/shell-util.js` (new) — `PWSH` constant; all PowerShell calls use PowerShell 7
- `src/cli/handlers.js` — empty `--db-root-password` allowed, `stack install --force` parsing, type fix
- `src/cli/help.js`, `README.md` — docs

### Changes Summary

Fixed broken PHP stop (watchdog survived), nginx install/start, MySQL service handling, install-all, hosts elevation, and several security issues (root password exposure, credential handling). Project rule: always use PowerShell 7 (`pwsh`), never Windows PowerShell.
