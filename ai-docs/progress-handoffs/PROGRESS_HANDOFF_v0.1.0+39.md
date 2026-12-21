# Progress Handoff

## Previous Session: Rust rewrite, Phase 7a: data-driven services + Redis and Mailpit (2026-11-22)

### Summary

The user split Phase 7 into **7a** (data-driven service definitions, plus Redis and Mailpit on Windows) and **7b** (cross-platform), and chose 7a for this session. 7a is done and ticked in `ai-docs/plans/RUST_REWRITE_PLAN.md`. Services are now described by a table of definitions. Redis 8.10.3 and Mailpit 1.34.0 install, run, stop and switch from it with no service-specific code. The user checked the GUI visually twice; their screenshot found blank space and noisy warnings on the dashboard, both fixed. The new `wsv` and `wsv-gui` are installed globally (the user OK'd it).

### What changed

- **`wsv-core/src/service/def.rs`** (new): `ServiceDef` per `ServiceKind` (`DEFS`, same order as the enum):
  - ids and names; `core` (part of "all"); the path/config env vars and default folder names; the process and marker executables; preserved items; ports; log files.
  - An optional `RunSpec`: argument template (`{listen}`, `{portN}`, `{install}`), folders to create, `ConfigTemplate`, `Health` (`Listening` / `RedisPing` / `Http`), `StopMethod` (`Kill` / `RedisShutdown`), start timeout and web port.
  - `ServiceKind::{id, display_name, stack_name, is_core}` now read from it.
- **`service/generic.rs`** (new): `Generic` runs any definition with a `RunSpec`:
  - Start: refuses a busy port, writes a missing config from the template, creates the folders, `spawn_background`, waits for the ports, then the health check.
  - Status: a failing health check makes the service `degraded`.
  - Stop: the definition's method, then force.
- **`service/probe.rs`** (new): Redis `PING` and `SHUTDOWN` and an HTTP/1.0 `GET`, over raw loopback TCP with a 500 ms timeout. Unit-tested against fake servers.
- **`ServiceKind`**: adds `Redis` and `Mailpit`; `COUNT = 5`.
  - Start order: mysql, redis, mailpit, php, nginx. Stop order: the reverse.
  - New `service::default_set(cfg, order)`: the core services plus installed optional ones. New `service::is_installed`.
- **`ServiceStatus.url`**: Mailpit's web UI. It is in `--json` (omitted when `None`).
- **`describe_installs`**: foreign processes are grouped per executable, e.g. `…\php-cgi.exe (PIDs 1, 2, 3, 4)`. A port held by a foreign copy of the same program is no longer also reported as "Port N is in use".
- **Config**: `Config` keeps a `Vec<StackPaths>` built from the definitions. Use `cfg.stack(kind)` or `cfg.nginx()/php()/mysql()`; the fields `cfg.nginx` etc. are gone. `platform::DefaultPaths` is now `{ tools, config, document_root }`.
- **Install, versions, logs and snapshot** read the definitions: preserved items, marker executable, running check, log files, and the process image names to list.
  - New `configure_generic`: writes the config template if missing.
  - Post-install notes for Redis and Mailpit.
- **Catalog**: `redis` 8.10.3 (`redis-windows/redis-windows` msys2 zip, Apache-2.0) and `mailpit` 1.34.0 (`axllent/mailpit` `windows-amd64` zip). Both SHA-256 values match GitHub's asset digests, Redis's release notes and the files downloaded here.
- **Redis run line**: `redis.conf --bind 127.0.0.1 --port 6379 --protected-mode yes --daemonize no --logfile {install}/logs/redis.log --dir {install}/data`.
  - The paths must be absolute: Redis `chdir`s into `--dir` while reading its options, so a relative log path fails ("Can't open the log file"). Found in the first real run.
  - The msys2 build accepts `C:/...` paths.
- **Mailpit run line**: `--smtp 127.0.0.1:1025 --listen 127.0.0.1:8025 --database data/mailpit.db --log-file logs/mailpit.log --disable-version-check`. Health check: `GET /livez`.
- **CLI**:
  - status/start/stop without a name use the default set. `install` without a name installs only nginx/php/mysql; `list` shows all five.
  - The status column width adapts to the names; the URL shows in the status line and the `-v` `web` row.
  - The menu offers all five; help and `about` updated.
- **GUI**:
  - `Svc::shown()` (core, installed or running). The dashboard and the tray show optional services only when shown, and Start/Stop all cover the shown ones.
  - Mailpit's card gets an **Open** button while it runs.
  - Issue and detail rows render only when non-empty (no blank space at the bottom of cards).
- **Sandbox**: `C:\tools\wsv-sandbox\sandbox-env.ps1` now sets `REDIS_PATH` and `MAILPIT_PATH`. Without them, a sandbox `stack list redis` showed `C:/tools/redis`.
- **Docs**: plan (7 split; 7a ticked; 7b written up), `AGENTS.md` (services-are-data rule, commands, layout, sandbox variables), `README.md` (Redis and Mailpit), `.env.example`.

### Verified

- **Gates:** `cargo fmt --check` and `clippy --workspace --all-targets -D warnings` pass. `cargo test --workspace` passes: core 98, CLI 6, GUI 10 unit + 10 headless (new: `optional_services_appear_once_installed`, and the stop-all order with Redis). The Linux `cargo check --workspace` passes. No tokio in the `wsv-cli` tree.
- **Sandbox real runs** (`target\release\wsv.exe`):
  - `install redis` and `install mailpit` (download, checksum, activate).
  - `start redis` and `start mailpit`, both listening on 127.0.0.1 only. `redis-cli SET`/`GET` works. `Send-MailMessage` to port 1025 shows in `/api/v1/messages`.
  - `install redis --force` while running: Redis stopped with `SHUTDOWN` (the RDB was saved), `data/` carried over, Redis restarted, and the key was still there.
  - `restart mailpit` kept its messages.
  - `stack stop` without a name stopped Mailpit and Redis and left the real stack alone.
- **GUI** (release, sandbox env): driven through UI Automation (`start-redis`, `start-mailpit`, then `open-mailpit` appears). The user checked it visually: first a screenshot with blank card space and 8-line PHP warnings, then "looks right" after the fix.
- **Live stack:** `stack status` exit 0 before and after; Nginx, PHP and MySQL running as found. The sandbox Redis and Mailpit are stopped again.
- **Installed:** `cargo install --path crates/wsv-cli|wsv-gui --locked --target-dir target`. The global `wsv stack status` is fine.

### Measurements

- **Benchmarks** (`bench.ps1 -Installed`, hyperfine `--warmup 5`, live stack up). The machine was paging heavily, so everything ran ~35% above Phase 6, including `--version`. Same-run comparison, new build / Phase 6 binary:

  | Command | New build | Phase 6 binary |
  |---|---|---|
  | `--version` | 13.2 ms | 13.1 ms |
  | `--help` | 12.6 ms | 11.9 ms |
  | `stack status` | 31.6 ms | 32.4 ms |
  | `stack list` | 13.6 ms | 13.0 ms (now 5 stacks) |
  | `site list` | 12.4 ms | 11.9 ms |

  No regression; within budget.
- **Sizes:** `wsv.exe` 3,501,568 bytes (+40 KB). `wsv-gui.exe` 10,737,664 bytes.
- **Disk:** 8.5 GB free on C: at the end.

### Notes for later

- **Disk and memory:**
  - C: ran out twice. The paging file has grown to 21.7 GB, and rustc failed with "paging file too small".
  - With the user's OK I deleted `%TEMP%\54mzvsn3` (a 5.3 GB leftover VS/MAUI installer cache).
  - The gates ran with `CARGO_TARGET_DIR=target\gate CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 -j 4`, because rust-analyzer locks proc-macro DLLs in `target\debug` (`cargo clean --profile dev` fails with access denied). `target\gate` was deleted at the end.
- Ports for Redis and Mailpit are fixed in their definitions (6379; 1025/8025). An env override could come later if anyone needs it.
- Mailpit stops with `Kill` (SQLite in WAL mode is crash-safe). Redis falls back to kill if `SHUTDOWN` is refused (e.g. `requirepass`, which is reported).
- `wsv-gui.exe` still has no icon resource.

### Files Modified (Current Session)

- New: `crates/wsv-core/src/service/{def.rs,generic.rs,probe.rs}`
- `crates/wsv-core/src/{config.rs,catalog.rs,logs.rs,process.rs,versions.rs}`, `crates/wsv-core/src/service/{mod.rs,mysql.rs,mysql_client.rs,nginx.rs,php.rs}`, `crates/wsv-core/src/install/mod.rs`, `crates/wsv-core/src/platform/{mod.rs,windows.rs,other.rs}`, `crates/wsv-core/src/site/mod.rs`
- `crates/wsv-cli/src/{cli.rs,stack.rs,menu.rs,config.rs}`
- `crates/wsv-gui/src/{model.rs,store.rs,tray.rs,pages/dashboard.rs}`, `crates/wsv-gui/tests/app.rs`
- `catalog/stacks.json`, `AGENTS.md`, `README.md`, `.env.example`, `ai-docs/plans/RUST_REWRITE_PLAN.md`, `ai-docs/prompts/AGENT_PROMPT.md`
- Outside the repo: `C:\tools\wsv-sandbox\sandbox-env.ps1` (`REDIS_PATH`, `MAILPIT_PATH`)

### Changes Summary

Services are now data. Redis and Mailpit are installable, optional services on Windows, in the CLI and the GUI, and the dashboard is cleaner. Next: Phase 7b (cross-platform).
