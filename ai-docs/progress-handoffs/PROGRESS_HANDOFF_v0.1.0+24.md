# Progress Handoff

## Previous Session: Upgrades, global link, latest stacks, MySQL migration (2026-11-18)

### Summary

- Linked `wsv` globally (pnpm 11: `pnpm add -g link:C:/tools/wsv`; `pnpm link --global` no longer exists). `wsv` works from any directory and is a live symlink to the repo.
- Upgraded all packages to latest incl. majors: `@clack/prompts` 1.9, `ky` 2.2, `adm-zip` 0.6 (ships own types → removed deprecated `@types/adm-zip`), `typescript` 7.0, `@types/node` 26. Fixed clack 1.x `validate(value)` now being `string | undefined`. Runtime-verified ky/adm-zip (nginx install, WordPress download + wp-config).
- Stacks updated to latest (user rule: always keep every stack on the newest version): Nginx 1.31.8 (mainline), PHP 8.5.12, MySQL 8.4.13 (newest MySQL 8). `config.js` stacks now have a `version` field. MySQL URL moved to `cdn.mysql.com` (dev.mysql.com/get returns 403).
- Reworked `stack install` to follow the version convention: extract to `<stack>-<version>`, back up `-default` to `-default.bak-<ts>`, copy into `-default`, restore config/data (php.ini; nginx conf/; mysql my.ini + data/), auto stop/start nginx/php, `.wsv-version` marker, "newer version available" notice. PHP upgrades reconcile php.ini (disables missing extensions / opcache on 8.5+).
- Upgraded live: nginx-default → 1.31.8, php-default 8.4.27 → 8.5.12 (`extension=imap` PECL and `zend_extension=opcache` auto-disabled), mysql-default → 8.4.13.
- Migrated MySQL data: old Windows service `MySQL` (C:\ProgramData\MySQL, 8.4.9) → `C:\tools\mysql\mysql-default` (8.4.13, initialized, root empty password like before). Database `multay-one` (25 tables, CHECKSUM TABLE identical) and user `multay-one@localhost` (same password hash + grants) copied.
- wsv now only manages MySQL from `mysql-default`; a foreign running MySQL service gets a clear "stop & disable" message.

### PENDING (user, admin terminal)

The old service still runs on port 3306. User will run (admin PowerShell 7):
`net stop MySQL` and `sc.exe config MySQL start= disabled`, then `wsv stack start mysql`.
Old data in C:\ProgramData\MySQL is kept as backup. Backups `nginx-default.bak-*`, `php-default.bak-*` can be deleted once verified.
Note: anything written to the old `multay-one` DB after the 2026-11-18 ~11:50 UTC dump is not in the new server.

### Files Modified (Current Session)

- `package.json`, `pnpm-lock.yaml` — upgrades
- `src/config.js` — latest versions + `version` field
- `src/commands/stack/install.js` — versioned install/upgrade flow, php.ini reconcile, my.ini default
- `src/utils/mysql-util.js` — `getMySQLServices`, managed vs foreign services
- `src/commands/start/start-mysql.js`, `src/commands/stop/stop-mysql.js` — foreign service handling
- `src/cli/handlers.js`, `src/menus/site-menu.js`, `src/commands/site/site-create.js` — clack 1.x validate
- `README.md` — pnpm 11 link, versions/upgrades, MySQL service notes

### Changes Summary

Dependencies and all stacks on latest versions; safe in-place upgrade mechanism; MySQL data migrated into the wsv-managed install.
