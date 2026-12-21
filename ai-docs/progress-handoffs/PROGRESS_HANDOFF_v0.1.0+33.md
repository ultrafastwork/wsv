# Progress Handoff

## Previous Session: Rust rewrite, Phases 0 + 1 (2026-11-21)

### Summary

Phase 0 (Scaffold) and Phase 1 (core + `stack status/start/stop/restart`) of `ai-docs/plans/RUST_REWRITE_PLAN.md` are done and ticked. The Rust `wsv` now does `stack status|start|stop|restart [nginx|php|mysql]` with `--json`, `-v` and `-q`, plus `completions <pwsh|bash|zsh|fish>`. It was tested against the real stack and a sandbox. All quality gates pass.

### What exists now

- **Workspace:** `Cargo.toml` (workspace deps, release profile from the plan), `rust-toolchain.toml`, `crates/wsv-core`, `crates/wsv-cli` (binary `wsv`), `crates/wsv-gui` (stub), `scripts/bench.ps1`. `/target` is gitignored.
- **wsv-core**
  - `config.rs`: env overrides (`NGINX_PATH`, `PHP_PATH`, `MYSQL_PATH`, new `*_CONFIG_PATH`, `DOCUMENT_ROOT`, `PHP_WORKERS`, `WSV_DATA_DIR`, `WSV_ENV_FILE`) and a `.env` parser. The `.env` is read, never applied to the process environment (`set_var` is unsafe).
  - `catalog.rs` (embeds `src/stacks.json`, validates it) and `version.rs`.
  - `process.rs`: a `Snapshot` (processes + TCP listen table, ~1 ms), managed vs foreign processes, watchdog detection (Rust and Node), waits and kills.
  - `platform/windows.rs`: Win32 only (Toolhelp, `NtQueryInformationProcess` for command lines, `GetExtendedTcpTable`, SCM, `CredReadW`, job objects, detached spawn). `platform/other.rs` holds stubs; the core passes `cargo check` for Linux.
  - `service/`: the `Service` trait, `nginx.rs` + `nginx_conf.rs` (migration ported line by line from the Node regexes), `php.rs` + `watchdog.rs`, `mysql.rs` (my.ini loopback, protocol-greeting probe, Windows service control, clean `SHUTDOWN`) and `mysql_client.rs` (password in a temp option file, SQL on stdin).
  - `secrets.rs`: reads `WSV_MYSQL_ROOT_PASSWORD` or the existing `wsv:mysql-root` credential (UTF-16, as written by the Node script).
- **wsv-cli:** clap derive, colored aligned status (●/◐/○, version, ports, PIDs, uptime), `fix:` hints on errors, exit code 3 from `status` when a service isn't fully running.
- **Tests:** 36 unit tests (catalog validation, versions, nginx migration and idempotence, my.ini edits, greeting parsing, `.env`, path matching, live Win32 checks).

### Verified on the real stack (left as found: all running, PHP under the Node watchdog)

- The Nginx migration produced byte-identical files on a sandbox copy of the real configs (`C:\tools\wsv-sandbox`). The sandbox start refused cleanly because the real Nginx held port 80, and named it as foreign.
- Nginx restart (migrate, `nginx -t`, graceful quit, relaunch), HTTP 200 afterwards.
- PHP restart replaced the Node watchdog. Killing a worker got it respawned after 2 s. Killing the watchdog took its workers down (job object).
- MySQL restart with a clean `SHUTDOWN` via the stored credential (no force-kill), with no temp option files left behind.
- Stop-all and start-all, `--json` piped into `ConvertFrom-Json`, `-q`.

### Bugs found and fixed during the session

1. **Hang when piping output.** Background services inherited wsv's stdout pipe (std spawns with handle inheritance on), so `wsv stack start --json | ConvertFrom-Json` never finished. Fix: `spawn_background` clears the inherit flag on wsv's std handles.
2. **Locked binary.** A running Rust watchdog locked `target\release\wsv.exe`. Fix: the watchdog runs from a copy, `%LOCALAPPDATA%\wsv\bin\wsv-php-watchdog.exe`.
3. **Slow service scan.** Reading every Windows service's binary path took 0.2 s. It now reads only services named like MySQL or owning a running mysqld.

### Benchmarks (hyperfine `--warmup 5`, this machine)

| Command | Rust | Node | Budget |
|---|---|---|---|
| `--version` | 12.1 ms (10.3 ms in a second run) | 172.7 ms | < 5 ms (missed, see below) |
| `--help` | 11.3 ms | 163.7 ms | < 5 ms (missed, see below) |
| `stack status`, all up | 31.5 ms | 838.8 ms | < 50 ms ✓ |
| `stack status`, all down | 26.4 ms | 815.7 ms | < 250 ms ✓ |

The 5 ms budget isn't reachable on this machine: a hello-world release `.exe` (the `wsv-gui` stub) takes 9.7 ms to start, and `wsv --version` adds < 1 ms on top. The plan table notes this. Release binary: 998,912 bytes (0.95 MiB).

### Open points for later phases

- Nginx `reload` (used by `site create`) is not ported yet: Phase 3.
- MySQL Windows-service start/stop has no live test, because no MySQL service exists on this machine (Phase 4).
- Watchdog interop: Node `wsv stack stop php` doesn't see the Rust watchdog (and the reverse works). Until Phase 6, start and stop PHP with the same implementation.

### Files Modified (Current Session)

- New: `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, `crates/**`, `scripts/bench.ps1`
- `.gitignore` (`/target`), `AGENTS.md` (Rust rules and layout), `README.md` ("Rust rewrite (in progress)")
- `ai-docs/plans/RUST_REWRITE_PLAN.md` (Phases 0–1 and the matching parity items ticked; notes added)

### Changes Summary

Rust workspace scaffolded. The core service layer and `stack status/start/stop/restart` are working and tested on the live stack, and they are 25–30× faster than Node. Next: Phase 2 (`stack install/list/use`).
