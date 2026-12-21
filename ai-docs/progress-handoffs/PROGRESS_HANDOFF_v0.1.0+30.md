# Progress Handoff

## Previous Session: Multi-version PHP (8.2 → 8.6) + 2026-11-19 security release

### Summary

Installed the 2026-11-19 PHP security releases side by side and switched the active PHP to 8.6.0. The release fixes CVE-2026-129289 (PHP-CGI/FPM request smuggling, relevant to wsv's php-cgi workers) plus several use-after-free RCEs, a session race, a serializer mismatch and a PHAR signature bypass.

- Downloaded the 5 nts x64 zips to `C:\tools\php\`; every SHA-256 matches the official `releases/sha256sum.txt`.
- Extracted each one to `C:\tools\php\php-8.2.36`, `php-8.3.37`, `php-8.4.28`, `php-8.5.13` and `php-8.6.0`.
- Each folder's `php.ini` is copied from the previous php-default ini, with `extension_dir` set to that folder's own `ext`.
  - 8.2–8.4 also get `zend_extension=opcache`, because OPcache is only built in from 8.5.
  - IMAP was not enabled in the old ini, so it is not needed.
- Every version loads with zero startup warnings, and its module list matches the old default. The exception is 8.2–8.4, which lack `lexbor`/`uri`; those modules are built in only from 8.5.
- 8.6.0 (VS18) ran without a new VC++ redistributable.
- Backed up the old php-default (8.5.12) to `php-default.bak-20261121`. php-default is now a real folder, an exact copy of php-8.6.0, with `extension_dir` set to `php-default\ext`.
- Added the switcher `C:\tools\php-use.ps1`, which lives outside the repo (C:\tools is on the User PATH).
  - Commands: `php-use list | current | <maj.min[.patch]>`.
  - It mirrors the chosen folder over php-default with `robocopy /MIR`, rewrites `extension_dir` and verifies `php -v`.
  - If workers are running, it stops and restarts PHP via `wsv stack stop/start php`.
- `src/stacks.json` now lists all 5 releases with `archives/` URLs, which stay valid after newer patches ship. The default is 8.6.0, and the CVE-affected 8.5.12 entry is removed.
- No generated nginx config uses `fastcgi_keep_conn` or upstream `keepalive`.

### Files Modified (Current Session)

- `src/stacks.json`
- `README.md` (version examples, `php-use` section)
- Outside repo: `C:\tools\php-use.ps1`, `C:\tools\php\php-*` folders

### Open Items

- `php.ini` sets `error_log = C:\ProgramData\php\php_errors.log`, but `C:\ProgramData\php` does not exist (this was already the case before the session).
- The User PATH has stale entries `C:\tools\php-default` and `C:\tools\nginx-default\bin`, which were left as they are.
- Not deleted, pending the user's decision: `php-default.bak-20261118T114434` (8.4.27), `php-default.bak-20261121` (8.5.12), `php-8.5.12`, `php-8.4.21`, old zips (8.2.31, 8.3.31, 8.4.21, 8.4.27-1, 8.5.6).
