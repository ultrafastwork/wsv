# Progress Handoff

## Previous Session: Rust rewrite, Phase 3 (2026-11-22)

### Summary

Phase 3 (sites + config) of `ai-docs/plans/RUST_REWRITE_PLAN.md` is done and ticked. The Rust `wsv` now has `site list/info/create/delete`, `config mysql-password`, hosts-file editing with UAC elevation, the OS keyring, the WordPress download and installer, Nginx `reload`, and the interactive menu. Every `site create`/`site delete` ran in `C:\tools\wsv-sandbox`. All quality gates pass.

### What exists now

- **New crates** (newest versions, all released within ~6 months): `keyring-core` 1.1.0 + `windows-native-keyring-store` 1.1.0 (what `keyring` 4.2 recommends for applications), `inquire` 0.9.5 (crossterm only), `sha1` 0.11.0 (wordpress.org publishes only SHA-1), `getrandom` 0.4.3.
- **wsv-core**
  - `site/mod.rs`: name rules (Node's), `list`, `info`, `preflight_create`, `create` (rollback of folder, DB and user, and Nginx config on any failure, and when the UAC prompt is declined), `delete_plan`, `preflight_delete`, `delete` (DB first; files only after that worked). The front end gathers every answer first, then calls the core.
  - `site/wordpress.rs`: SHA-1-checked download and extraction, `wp-config.php` with local salts (hand-ported define matching, no regex crate), the installer as a raw HTTP POST to 127.0.0.1 with `Host: <site>.local` (no hosts file needed). It waits until Nginx serves the site, because `nginx -s reload` returns before new workers take over. Also reads the WordPress version.
  - `hosts.rs`: pure add/remove/has (Node's line rules, CRLF kept), host-name validation, direct write, and on access denied `wsv hosts-helper` run elevated via `ShellExecuteExW` "runas" (hidden). The helper edits only files named `hosts`. `WSV_HOSTS_FILE` overrides the path.
  - `secrets.rs`: keyring entry with an explicit target `wsv:mysql-root` (`WSV_CREDENTIAL_TARGET` overrides it) and Local persistence; `resolve_mysql_root` (flag → env/.env → keyring).
  - `service/mysql_client.rs`: values as hex literals plus `PREPARE … EXECUTE USING ?`, with `QUOTE()` on the server where MySQL needs literals. Option file now has `host=127.0.0.1`, `port=<my.ini port>`, `default-character-set=utf8mb4`.
  - `service/nginx.rs` / `nginx_conf.rs`: `server_block` (byte-identical to Node, checked against `generateServerBlock`), `add_include`/`remove_include`, `create_site_config`, `delete_site_config`, `reload`, `is_running`.
  - `platform/windows.rs`: `is_elevated`, `run_elevated`, `quote_arg`, `copy_to_clipboard`, `hosts_file`, `credential_store`. shell32 and user32 functions are loaded on demand (`system_fn`). The old windows-sys `read_credential` is gone.
  - `stack stop mysql` without a stored password now tries an empty root password for a clean `SHUTDOWN` before force-killing.
- **wsv-cli:** `site list|info|create|delete`, `config mysql-password [--delete] [--password-stdin] [-y]`, hidden `hosts-helper`, `prompt.rs` (inquire; never prompts with `--json`, `-q` or without a terminal, and fails with the flag to use instead), `menu.rs` (bare `wsv` in a terminal; without one it prints help and exits 2). `build.rs` delay-loads `user32.dll` (crossterm imports it), which kept startup at Phase 2 speed.
- **Tests:** 77 (71 core, 6 CLI). New tests cover site names, DB names, admin fields, listing/info, server block vs Node, include add/remove, hosts add/remove/has/edit/helper guard, wp-config (incl. bad samples), salts, random strings, base64url, form encoding, chunked HTTP, page titles, the WordPress version, SQL hex/escaping (an injection string never appears in the SQL), a keyring round trip (non-ASCII), arg quoting and lazy DLL loading.

### Bugs found and fixed (Node has them too)

1. `run_sql` never passed the MySQL port, so with a sandbox MySQL on 3307 every query went to the real server on 3306.
2. The mysql client on Windows used the console code page (cp850) as its charset, so `ALTER USER … IDENTIFIED BY` hashed a converted password while logins sent UTF-8: any non-ASCII root password locked you out. Fixed with `default-character-set=utf8mb4`.
3. `localhost` made each mysql client call wait ~2 s for `::1`. Now `host=127.0.0.1`: `site delete` dropped from 6.5 s to 0.44 s. (`root@localhost` still matches.)
4. `wp-config.php` now uses `DB_HOST 127.0.0.1:<port>` when MySQL isn't on 3306 (else `localhost`, as in Node).

### Verified

- Sandbox (`*_PATH`, `*_CONFIG_PATH`, `DOCUMENT_ROOT`, `WSV_DATA_DIR`, `WSV_HOSTS_FILE=C:\tools\wsv-sandbox\etc\hosts`, `WSV_CREDENTIAL_TARGET=wsv:sandbox-test`, sandbox MySQL on 3307):
  - `site create` with the real Nginx holding port 80: everything created, Nginx start fails cleanly with a warning, installer skipped with a note.
  - Rollback: `sites.conf` made read-only, so the Nginx step failed after DB + WordPress existed. Folder, Nginx dir, DB and user were all removed.
  - Guards: existing folder and existing database refused before anything is created.
  - Full path: real Nginx/PHP stopped briefly through Node, sandbox Nginx/PHP started with Rust. `site create shop -y --title …` reloaded Nginx and installed WordPress ("Sandbox Shop" served, wp-login 200, 125 ms warm page). `site info -v`, `site list --json` worked; `site delete -y` dropped everything and reloaded (404 afterwards). Real Nginx/PHP were restarted through Node, so PHP is under the Node watchdog again.
  - Hosts: needs-admin path (write denied, read allowed) gave `hosts.status = needs_admin` with the manual line and no prompt. The helper refuses non-`hosts` files.
  - `config mysql-password`: set a non-ASCII password (found the old empty one, ran `ALTER USER`, stored it), verify-only path, `--delete -y`, non-interactive refusals. Rust → Node and Node → Rust credential reads both checked. The sandbox root password is back to empty, and the test credential is deleted.
- Real stack (allowed commands only): Rust `stack stop mysql` did a clean `SHUTDOWN` with the real `wsv:mysql-root` credential read through keyring-core, then `stack start mysql`. Left as found: all three running.
- **Checked with the user at the end of the session:** the UAC prompt path (the elevated `wsv hosts-helper` removed the sandbox entry), the interactive prompts with the clipboard choice, and the menu all work.
- **Bug found then and fixed:** `spawn_background` used `DETACHED_PROCESS`, so mysqld 8.4's server child got its own visible console (a Windows Terminal tab); closing it killed MySQL. Background services now get a hidden console (`CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP`, breakaway as before). Real and sandbox MySQL were restarted with the fix and no windows remain.
- Sandbox helpers (outside the repo): `C:\tools\wsv-sandbox\sandbox-env.ps1 <wsv args>` (or `wsvs.ps1`) runs the release `wsv` against the sandbox. When a check needs the user, ask in a chat dialog and give one exact line to run.

### Benchmarks (hyperfine `--warmup 5`, all services up)

The machine was ~1.5× slower than last session (Node `--version` 177 → 273 ms), so all absolute numbers are higher:

| Command | Rust | Node | Budget |
|---|---|---|---|
| `--version` | 17.0 ms | 273.4 ms | < 5 ms (not reachable) |
| `--help` | 17.2 ms | 267.2 ms | < 5 ms (not reachable) |
| `stack status`, all up | 43.7 ms | 1225.6 ms | < 50 ms ✓ |
| `stack list` | 21.4 ms | 277.1 ms | < 20 ms (15.0 ms last session under normal load) |
| `site list` | 18.2 ms | 270.8 ms | n/a |

A/B in one hyperfine run (200 runs, `--version`): previous commit 22.9 ms, this one 22.4 ms. Before delay-loading user32 it was +5 ms. Release binary: 3,486,720 bytes (3.33 MiB, up from 2.85 MiB: inquire/crossterm, keyring store).

### Sandbox notes

- New: `C:\tools\wsv-sandbox\etc\hosts` (fake hosts file). `C:\tools\wsv-sandbox\www` was removed again; the sandbox `sites.conf` holds only the upstream include.
- A reusable env script and full-run script were in the session scratchpad (not in the repo). Set the same variables as above to reproduce.
- Running Node `stack start php` inside a captured shell keeps the pipe open (the Node watchdog inherits it), so the calling command never returns. Rust doesn't do this.

### Files Modified (Current Session)

- `Cargo.toml`, `Cargo.lock`, `crates/wsv-core/Cargo.toml`, `crates/wsv-cli/Cargo.toml`
- New: `crates/wsv-core/src/{hosts.rs,site/mod.rs,site/wordpress.rs}`, `crates/wsv-cli/src/{site.rs,config.rs,prompt.rs,menu.rs}`, `crates/wsv-cli/build.rs`
- `crates/wsv-core/src/{lib.rs,secrets.rs,install/mod.rs,install/download.rs,platform/windows.rs,platform/other.rs,service/mod.rs,service/mysql.rs,service/mysql_client.rs,service/nginx.rs,service/nginx_conf.rs}`
- `crates/wsv-cli/src/{cli.rs,main.rs}`
- `scripts/bench.ps1` (adds `site list`), `README.md`, `ai-docs/plans/RUST_REWRITE_PLAN.md`

### Changes Summary

Sites, hosts, keyring, WordPress, Nginx reload and the menu are ported to Rust and tested in the sandbox, including a full WordPress install and rollback. Three latent MySQL client bugs (shared with Node) are fixed. Next: Phase 4 (parity sign-off).
