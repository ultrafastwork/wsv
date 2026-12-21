# Progress Handoff

## Previous Session: Rust rewrite, Phase 2 (2026-11-22)

### Summary

Phase 2 (`stack install/list/use`) of `ai-docs/plans/RUST_REWRITE_PLAN.md` is done and ticked. The Rust `wsv` now downloads, verifies, extracts and activates catalog releases, lists installed and available versions, and switches between installed versions, with backups, config/data carry-over and rollback. Every install and switch was tested in `C:\tools\wsv-sandbox`. All quality gates pass.

### What exists now

- **New crates** (all released within the last 5 months, newest versions): `ureq` 3.5.2, `sha2` 0.11.1, `zip` 9.8.1 (deflate only, no default features), `indicatif` 0.18.6 (CLI only).
- **TLS:** rustls + ring on Windows. Other targets use `rustls-no-provider`, because ring needs a C compiler for its target and the Linux `cargo check` gate runs from Windows. Phase 7 has to pick a provider natively. `native-tls` was ruled out: its last release is from 2026-02.
- **wsv-core**
  - `install/mod.rs`: `install()` (resolve the release, "already installed" / "upgrade available" no-ops, MySQL guards, download or reuse the versioned folder, activate), `activate()` (stop if running, move `-default` aside as `.bak-<UTC stamp>`, parallel copy, move preserved items, configure, restart; on failure restore the backup and restart), `assert_can_activate()` (MySQL running / downgrade), post-install notes.
  - `install/download.rs`: streamed HTTPS download with SHA-256 while it arrives; HTTPS-only redirects; 20 s connect, 60 s response, 60 s per-read stall timeouts; the file is deleted on any failure.
  - `install/archive.rs`: parallel zip extraction (one archive handle per thread, CRC checked), refusing absolute, `..` and symlink entries; staging folder plus single-top-folder flattening as in Node.
  - `install/configure.rs`: pure string ports of the Node regexes: php.ini reconcile (disable/re-enable extensions, OPcache before/after 8.5, `extension_dir` retarget), `php.ini-development` fallback, blueprint my.ini `basedir`, default my.ini, nginx.conf `server_names_hash_bucket_size` and the sites.conf include.
  - `versions.rs`: `installed_versions`, `list` (`StackVersions` with an `active_state`), `use_version` with backup pruning.
  - `fsutil.rs`: parallel `copy_dir`, byte-wise `is_backup_redundant`, `with_path` errors that name the file, UTC backup stamps.
  - `Reporter` gained default methods `note`, `progress_start/advance/end`; `ServiceKind::stack_name()` ("PHP" vs "PHP FastCGI"); `Nginx::sites_conf()` is public.
- **wsv-cli:** `stack install [stack] [--version V] [-f]`, `stack list [stack]`, `stack use <stack> [version]`, all with `--json` (`{ok, results:[{ok, stack, action, ..., warnings, elapsed_ms}]}` and `{ok, stacks:[...]}`), `-q`, `fix:` hints. Download and extraction show an indicatif bar on stderr (hidden when not a terminal, with `--json` or `-q`).
- **Tests:** 55 (50 core, 5 CLI). New: php.ini reconcile both directions plus idempotence, OPcache detection, extension_dir retarget, dev-ini fallback, my.ini, nginx.conf, include parsing, zip flattening and bad archives, safe paths, tree copy/compare, UTC stamps, version folders, listing.
- `scripts/bench.ps1` also times `stack list`.

### Verified in the sandbox (`C:\tools\wsv-sandbox`, all `*_PATH`/`*_CONFIG_PATH`/`WSV_DATA_DIR` overridden)

- Fresh installs: PHP 8.6.0 (fallback php.ini), MySQL 8.4.13 (268 MB download, default loopback my.ini), Nginx `--force` reinstall (conf kept).
- `install php --version 8.4`: OPcache added, a fake extension disabled, backup kept. `use php 8.6`: OPcache commented out again, redundant backup pruned, 0.6 s.
- Errors: unknown versions, invalid specs, not-in-catalog, `--version` without a stack, already active/installed (exit 0).
- MySQL: downgrade refused; `my.ini` and `data/` carried over; not-in-catalog warning; with the sandbox MySQL running on port 3307, install/use refused with `wsv stack stop mysql` as the fix.
- Rollback: a locked file in `-default` → "left unchanged"; a locked file in the source version → backup restored, php.ini intact, and the error names the locked file.
- Running services: real Nginx stopped briefly, then sandbox Nginx running → `install nginx --force` stopped, swapped and restarted it (HTTP 200). Real PHP stopped briefly, then sandbox PHP running → `use php 8.4` stopped, swapped, reconciled php.ini and restarted it.
- The real stack was left as found: all running, Nginx and PHP restarted through Node (`node index.js stack start ...`), so PHP runs under the Node watchdog again. `install`/`use` never ran against the real paths; only read-only `list`/`status` did (the `stack list` output matches Node).

### Sandbox notes

- The sandbox Nginx conf and `sites.conf` (copied from the real stack in Phase 1) still included `C:/ProgramData/nginx/...`; that duplicated the PHP upstream once install added the sandbox include. Those real includes were removed from the sandbox copies only.
- Don't run Node `install`/`use` against the sandbox: Node hardcodes `C:/ProgramData/nginx` and checks PHP processes globally.

### Benchmarks (hyperfine `--warmup 5`, all services up)

| Command | Rust | Node | Budget |
|---|---|---|---|
| `--version` | 11.5 ms | 176.8 ms | < 5 ms (not reachable, see plan) |
| `--help` | 13.5 ms | 191.6 ms | < 5 ms (not reachable) |
| `stack status`, all up | 33.2 ms | 899.0 ms | < 50 ms ✓ |
| `stack list` | 15.0 ms | 184.1 ms | < 20 ms ✓ |

Release binary: 2,983,936 bytes (2.85 MiB), up from 0.95 MiB (rustls, ring, webpki roots, zip, indicatif). Startup time didn't change.

### Open points for later phases

- MySQL backups don't hold `my.ini`/`data/` (moved into the new install, as in Node), so the downgrade hint "restore a `.bak-*` folder" can't restore old data. Noted for Phase 4.
- `Snapshot::managed` treats a process with an unreadable path as managed, so a process that is still exiting makes `start` report "already running" (seen when Node's `stop nginx` returned early). Noted for Phase 4.
- macOS/Linux have no TLS crypto provider yet (Phase 7).
- Still open from Phase 1: Nginx `reload` (Phase 3), live test of MySQL Windows-service control (Phase 4), mixing Node and Rust PHP watchdogs.

### Files Modified (Current Session)

- `Cargo.toml`, `Cargo.lock`, `crates/wsv-core/Cargo.toml`, `crates/wsv-cli/Cargo.toml`
- New: `crates/wsv-core/src/{fsutil.rs,versions.rs,install/{mod,download,archive,configure}.rs}`
- `crates/wsv-core/src/{lib.rs,service/mod.rs,service/nginx.rs}`
- `crates/wsv-cli/src/{cli.rs,output.rs,stack.rs}`
- `scripts/bench.ps1`, `README.md`, `ai-docs/plans/RUST_REWRITE_PLAN.md`

### Changes Summary

`stack install/list/use` are ported to Rust and tested in the sandbox, including rollback and running-service switches. `stack list` runs in 15 ms (12× faster than Node). Next: Phase 3 (sites + config).
