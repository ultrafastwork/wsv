# Progress Handoff

## Previous Session: Security, correctness & performance overhaul (2026-11-18)

### Summary

Full code review, then fixed every finding. All changes verified live on this machine.

**Security**

- Nginx listened on all interfaces (`listen 80;`) and Windows Firewall allows nginx
  inbound on the Public profile: uninstalled WordPress sites could be taken over from
  any network. Now `listen 127.0.0.1:80;` in generated site configs and nginx.conf;
  existing configs are migrated automatically on Nginx start/reload/install.
- MySQL X Protocol port 33060 listened on `::` (my.ini only set `bind-address`).
  `mysqlx-bind-address=127.0.0.1` is now written to new my.ini files and added to
  existing ones on `stack start mysql` / install.
- PHP location now has `try_files $uri =404;` (blocks `/upload.jpg/x.php`); the
  fallback php.ini sets `cgi.fix_pathinfo=0`; duplicate `fastcgi_params` include removed.
- WordPress salts are generated locally (`crypto.randomBytes`) instead of being fetched
  from api.wordpress.org into PHP code; wp-config creation fails if any placeholder
  can't be replaced.
- Stack downloads are SHA-256 verified (`sha256` in `src/config.js`; PHP hash matches
  php.net's official sha256sum.txt; nginx/MySQL hashes computed from the official
  downloads). WordPress zip verified against wordpress.org's `latest.zip.sha1`.
- MariaDB URL moved from a third-party mirror to archive.mariadb.org.
- New env var `WSV_WP_ADMIN_PASSWORD`; help/README recommend env vars over password flags.

**Bugs**

- `site create`/`delete` no longer stop+start Nginx (which could `process.exit` mid-way
  and leave Nginx down): `reloadNginx()` runs `nginx -t` then `nginx -s reload`, never exits.
- Failed stack upgrade now restores the previous `-default` folder (incl. moved
  my.ini/data) instead of leaving a half-copied folder.
- `site delete` checks MySQL first, keeps files if DB/user drop fails, and can clean up
  leftovers when the site folder is already gone.
- MySQL stops with SQL `SHUTDOWN` (stored/env password) instead of `taskkill /F`;
  Nginx with `nginx -s quit`. Force-kill fallbacks only target processes from wsv's
  own install dirs.
- "Started" now means ready: MySQL waits for its port, PHP for all worker ports;
  missing php-cgi.exe is reported. Restart reports failures properly.
- Site names validated for create: ≤27 chars (MySQL user limit), start/end alphanumeric,
  no Windows reserved names (shared `validateSiteName`).
- `.env` is loaded by the global `wsv` command too (`src/env.js`).
- `tsc` was silently running TypeScript 5.9 (stale link); with the declared TS 7 it
  needs `"types": ["node"]` in tsconfig.json — added, lint passes.
- AGENTS.md runtime updated to Node >= 24 (matches package.json engines).

**Performance**

- PHP runs a pool of `PHP_WORKERS` (default 4) php-cgi processes on ports 9000+ behind an
  Nginx `upstream php_backend` (`C:/ProgramData/nginx/php-upstream.conf`, included first
  in sites.conf). Measured: 8 requests 18.0s sequential vs 4.7s parallel.
- Process checks call `tasklist` directly (no cmd/find pipeline); MySQL service query
  and Credential Manager lookups cached per run; `isAdmin` cached.
- `ping`-based busy sleeps replaced with async waits; start/stop commands are async.
- Downloads streamed to disk + hashed; extraction via Windows `tar.exe` (adm-zip removed).
- `generateRandomString` uses `crypto.randomInt` (no modulo bias).

### Files Modified (Current Session)

- New: `src/env.js`, `src/utils/process-util.js`, `src/utils/archive-util.js`
- `src/config.js`, `src/cli/handlers.js`, `src/cli/help.js`, `src/menus/site-menu.js`
- `src/commands/stack/index.js`, `src/commands/stack/install.js`
- `src/commands/{start,stop,restart,status}/*`
- `src/commands/site/site-create.js`, `site-delete.js`, `site-info.js`
- `src/utils/{nginx,mysql,php,wp,string,admin,credential}-util.js`, `php-watchdog.js`
- `package.json` (adm-zip removed, `wsv` script), `pnpm-lock.yaml`, `tsconfig.json`
- `README.md`, `AGENTS.md`, `.env.example`

### Verification (live)

- `pnpm lint` clean (TypeScript 7).
- `stack restart nginx|php|mysql`, `stack stop`, `stack start` all succeed; MySQL log
  shows "Received SHUTDOWN from user root … Normal shutdown".
- Port 80 and 3306/33060 listen on 127.0.0.1 only; LAN IP request refused.
- `site create wsvtest --yes --skip-hosts --skip-install`: checksum-verified WP download,
  local salts, graceful reload. WP install via curl --resolve: Success. `/x.jpg/y.php` → 404.
- Broken nginx config: restart refused, reload refused, running Nginx untouched.
- `site delete` with MySQL stopped: nothing deleted. With folder missing: leftovers removed.
- `stack install nginx --force`: checksum verified, conf preserved, Nginx back up.
  Bad checksum → rejected, file deleted.
- Not tested: hosts-file UAC flow (shell not elevated), a forced activation failure.

### Machine state changes

- `C:/tools/nginx/nginx-default/conf/nginx.conf`: `listen 127.0.0.1:80;`
- `C:/ProgramData/nginx/php-upstream.conf` created; sites.conf includes it.
- `C:/tools/mysql/mysql-default/my.ini`: added `mysqlx-bind-address=127.0.0.1`.
- Windows Firewall "nginx" inbound Allow rules (Public) left as-is; harmless now that
  Nginx binds to loopback, but the user may remove them.
