# Progress Handoff

## Previous Session: Rust rewrite, Phase 4 (2026-11-22)

### Summary

Phase 4 (parity sign-off) of `ai-docs/plans/RUST_REWRITE_PLAN.md` is done and ticked. Every command was compared with `node index.js` for output, exit codes and edge cases. Read-only commands and start/stop/restart ran on the real stack; install, use, site create/delete and the MySQL service test ran in the sandbox. Both known items are resolved, one real bug was found and fixed, and the deliberate differences are now listed in a table in the plan. All quality gates pass.

### What changed

- **Known item 1 (MySQL backups), decided and done:** on a MySQL version change, `activate` copies `my.ini` and `data/` into the new install instead of moving them, so `mysql-default.bak-*` is a complete pre-upgrade install. A reinstall of the same version still moves them (fast). The downgrade refusal now says how to go back (stop MySQL, rename the backup to `mysql-default`), and `use`/`install` print the same note. Tested in the sandbox with a fake `mysql-8.4.99`: switch, downgrade refused, rename back, MySQL started on the old data. The real data dir is ~925 MB, so a real upgrade copies for a few seconds.
- **Known item 2, fixed:** `list_processes` drops processes that have already exited (exit code ≠ STILL_ACTIVE, or vanished since the toolhelp snapshot). Only "access denied" processes are kept with an unknown path.
- **Bug found and fixed (Node doesn't have it):** `Handle::open_process` used `then_some(Self(h))`, which builds the handle eagerly. On failure it dropped a null handle, and `CloseHandle(NULL)` replaced `ERROR_ACCESS_DENIED` with `ERROR_INVALID_HANDLE`. Effects: a non-admin terminal didn't see a MySQL running as a Windows service (status "stopped", start failed on a busy port), and `pid_alive` treated SYSTEM processes as already dead. Now `then(|| …)`, with tests (`lists_processes_it_cannot_open`, `failed_open_keeps_error_code`).
- **Windows service control tested live** with `C:\tools\wsv-sandbox\scm-test.ps1`, which the user ran elevated twice. It registers a temporary `wsv-sandbox-mysql` service for the sandbox MySQL (3307) with `mysqld --install-manual`, runs wsv start/status/stop/restart through it, waits for flag files while the non-admin side is tested, then deletes the service. Results: elevated start/stop/restart via SCM work, and status shows `service  Windows service "wsv-sandbox-mysql"`. Non-admin (after the fix): status "running", start says "already running", stop/restart fail with "Administrator privileges are required…" plus `net stop` hint, exit 1. Non-admin start of a stopped service gives the same error with `net start`. The service is gone (`sc query` → 1060).
- **Site paths:** `Config::site_dir` joins with the document root's own separator (`C:/www/blog`, not `C:/www\blog`).
- **`site info` times:** human output shows local time (`2026-11-22 03:29:36`, via `platform::utc_offset_secs` = `SystemTimeToTzSpecificLocalTime`, rounded to whole minutes); `--json` keeps ISO 8601 UTC. `iso8601` now reuses `fsutil::civil_from_days`. New windows-sys feature: `Win32_System_Time`.
- **Plan:** Phase 4 ticked; new section "Deliberate differences from Node" (exit codes 2/3, mysql client host/charset/port, `DB_HOST`, MySQL backup copy, `.env` location, extra overrides, local times, no prompts without a terminal, the watchdog) and the transition caveat below.

### Parity results (Rust vs Node)

- Same behavior: status/start/stop/restart messages and order (start: mysql, php, nginx; stop: nginx, php, mysql), "already running"/"not running", foreign processes, `stack list` content, unknown catalog/installed version errors (same text plus `fix:`), `site list/info` content, name validation, `site delete` of a missing site (drops leftovers, as Node), `-y` without an admin password (site created, installer skipped, exit 0), PHP started before the installer, opcache toggled across PHP 8.4 ↔ 8.6 with `stack use`.
- Deliberate differences: see the plan's table.
- **Transition caveat (not fixable before Phase 6, Node code is frozen):** Node's `stack stop php` doesn't know the Rust watchdog (`wsv-php-watchdog.exe`). It reports "stopped" and the Rust watchdog respawns the workers. Seen live. Rust does stop Node's watchdog. Hand PHP back with `wsv stack stop php` (Rust), then `node index.js stack start php`.

### Verified

- Real stack: Rust `stack stop` (all) → Node saw all stopped; `stop` again → "not running" ×3, exit 0; Rust `start` (all) → Node saw all running; `restart nginx|php|mysql`; killed a php-cgi worker → respawned by the Rust watchdog. PHP handed back to the Node watchdog (`node … php-watchdog.js` PID confirmed). All three running at the end, as found.
- Sandbox: site create (`--skip-install`, real Nginx on :80 → warning as designed), info, list, delete; install/use edge cases; MySQL switch/restore; Windows-service test. Sandbox state at the end matches the start: all services stopped, PHP 8.4.28 active, no sites, hosts file only `localhost`.
- The sandbox MySQL root password was not empty at the start of the session (probably set during the user's interactive check last session) and no sandbox credential was stored. It was reset to empty with an `--init-file` restart. The sandbox only.
- One slip: an edge-case batch ran `site delete nope -y` against the real stack. It found nothing (no folder, no config, `DROP … IF EXISTS` had nothing to drop), and the real hosts file is unchanged (last written 2026-11-20).

### Benchmarks (hyperfine `--warmup 5`, all services up)

| Command | Rust | Node | Budget |
|---|---|---|---|
| `--version` | 11.1 ms | 166.9 ms | < 5 ms (not reachable) |
| `--help` | 11.2 ms | 167.1 ms | < 5 ms (not reachable) |
| `stack status`, all up | 31.1 ms | 843.5 ms | < 50 ms ✓ |
| `stack list` | 13.7 ms | 176.3 ms | < 20 ms ✓ |
| `site list` | 12.9 ms | 175.6 ms | n/a |

Release binary: 3,489,280 bytes (3.33 MiB, +2.5 KB). Tests: 82 (76 core, 6 CLI).

### Files Modified (Current Session)

- `crates/wsv-core/Cargo.toml` (windows-sys `Win32_System_Time`)
- `crates/wsv-core/src/platform/{windows.rs,other.rs}`, `process.rs`, `install/mod.rs`, `config.rs`, `fsutil.rs`, `site/mod.rs`, `service/watchdog.rs`
- `crates/wsv-cli/src/site.rs`
- `README.md`, `ai-docs/plans/RUST_REWRITE_PLAN.md`
- Outside the repo: `C:\tools\wsv-sandbox\scm-test.ps1` (elevated SCM test) and its `scm-test.log`

### Changes Summary

Parity with Node is signed off. MySQL upgrades now keep a restorable backup, exited processes no longer count as running, and a handle bug that hid SYSTEM-owned processes (MySQL as a Windows service) from non-admin terminals is fixed. Windows-service control is verified live. Next: Phase 5 (GUI with NSH).
