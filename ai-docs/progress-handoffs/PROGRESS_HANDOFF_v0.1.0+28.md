# Progress Handoff

## Previous Session: Review follow-up — installer data-loss fix, managed-process detection, arg parsing (2026-11-18)

### Summary

Second full code review, then fixed every finding. All changes verified live on this
machine (full stop/start/restart cycle, installer rollback with a locked file, hosts
parsing, SQL mode guard, argument parsing).

**Bugs**

- **Installer could delete the live install** (`src/commands/stack/install.js`):
  `backupPath` was set before `rename(installPath, backupPath)`. If the rename failed
  (a file locked by a running mysqld, an editor, antivirus…), the rollback ran
  `rm(installPath)` on the *real* install. Reproduced on a dummy folder (deleted
  config, binary and `data/auto.cnf`). Now `backupPath` is set only after the rename
  succeeds; a failed rename leaves the install untouched, and a stopped Nginx/PHP is
  started again. Verified on the real Nginx install with `conf/mime.types` locked:
  "existing installation was left unchanged", files byte-identical afterwards.
- `wsv stack install mysql --force` now refuses while MySQL runs (it was never stopped,
  so the folder swap always failed; stopping it could mean a force-kill, after which
  MySQL can't be upgraded safely).
- Argument parsing (`src/cli/handlers.js`) now uses `node:util` `parseArgs`: flags may
  come before the site name (`wsv site create --yes demo` used to fail;
  `wsv site delete -y blog` targeted a site named "-y"). Unknown flags, missing values
  and extra positionals are errors with a usage line.
- Process detection is per install, not per image name: an `nginx.exe` / `php-cgi.exe`
  / `mysqld.exe` from another install is reported as "not managed by wsv" instead of
  counting as running. Start checks the port first (Nginx 80, PHP 9000+, MySQL 3306)
  so a foreign listener can't fool the readiness check.
- PHP watchdog is matched by its full script path (not any `php-watchdog.js`).
- Hosts file: entries are parsed (multiple names per line, trailing comments, any
  case). Removal strips only the hostname from shared lines. The elevated (UAC)
  PowerShell path implements the same logic; both tested on sample content.
- `runMySQL` turns off `NO_BACKSLASH_ESCAPES` for its session, so `escapeSqlString`
  is correct on any server sql_mode (tested against live MySQL).

**Performance** (measured, old → new)

- restart nginx 2.7 → 1.5 s, restart php 3.6 → 2.4 s, stop all 8.2 → 7.0 s,
  start all 5.1 → 4.0 s; status and restart mysql unchanged (~0.7 s / ~7 s).
- One cached CIM process snapshot per command (name, PID, path, command line)
  replaces separate tasklist + PowerShell calls; invalidated on start/stop.
- Stop paths wait on the known PIDs with `process.kill(pid, 0)` (no child process per
  poll). Nginx start waits for the port / an early exit instead of a fixed 1 s sleep.
- `restart nginx` validates the config once (was twice). MySQL service query filters
  in WQL. `site create` sets up DB + user + grant in one `mysql` call.

**Cleanup**

- Removed unused `src/utils/path-util.js` and the unused MariaDB/PostgreSQL config
  entries (also from `.env.example`).

### Not changed (deliberately)

- `run-hidden.vbs` (VBScript) still launches mysqld and the PHP watchdog. Microsoft is
  phasing VBScript out; it was introduced in v0.1.0+4 because plain detached spawns
  showed console windows. Replacing it needs a visual check that no window appears.
- `php83.conf` keeps its name (renaming needs a migration of existing configs).
- Note: `tasklist` costs ~170 ms warm (an earlier 650 ms figure was a cold start).

### Files Modified

- `src/utils/process-util.js` — process snapshot, managed/foreign split, `waitForExit`
- `src/utils/php-util.js`, `nginx-util.js`, `mysql-util.js`, `hosts-util.js`
- `src/commands/stack/install.js`
- `src/cli/handlers.js`, `index.js`
- `src/commands/{start,stop,status,restart}/*` (nginx/php/mysql)
- `src/commands/site/site-create.js`
- `src/config.js`, `.env.example`, `README.md`
- Deleted: `src/utils/path-util.js`

### Current State

- `pnpm lint` (tsc) passes; all three services running.
- Old `MySQL` Windows service (C:\ProgramData\MySQL) is still installed but stopped.
