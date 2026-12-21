# Progress Handoff

## Current Session: Valkey as a stack option, and the wsv icon in the executables (DONE)

The user asked for (1) Valkey, the BSD-licensed Redis fork, as a stack option next to Redis (Redis stays), and (2) the wsv logo as the app's window icon and in Windows search instead of the un-branded exe icon, with `wsv-logo.png` moved to a proper folder.

### Decisions

- **Valkey is a data-driven optional service** (`ServiceKind::Valkey`, between Redis and Mailpit), run by `service::generic` exactly like Redis: `valkey-server valkey.conf --bind 127.0.0.1 --port 6379 --protected-mode yes --daemonize no --logfile {install}/logs/valkey.log --dir {install}/data`, health = `PING`, stop = `SHUTDOWN` (Valkey speaks the Redis protocol, so `Health::RedisPing` / `StopMethod::RedisShutdown` are reused). Preserved: `valkey.conf`, `data/`. Env: `VALKEY_PATH`, `VALKEY_CONFIG_PATH`; folder `C:/tools/valkey`.
- **Same port as Redis (6379)**, so Redis clients and WordPress object-cache plugins work unchanged. Both can't listen at once, so a new `ServiceDef::yields_to` field: Redis has `yields_to: Some(Valkey)`. `service::startable(kinds)` drops a service whose `yields_to` target is in the list; used by `wsv stack start` (no name) and the GUI's **Start all** (`store.rs` `act_all`). Stop-all, status and the supervisor's adoption still cover both. `wsv stack start redis` still works by name (it fails with a clear "port 6379 is in use by valkey-server.exe" while Valkey runs). Chosen over a different port (6380) to keep Valkey drop-in.
- **Catalog**: Valkey 9.1.4 (newest Windows build, 2026-11-19) from [valkey-windows/valkey-windows](https://github.com/valkey-windows/valkey-windows) (msys2 zip, the sibling of the redis-windows project the Redis entry uses; upstream Valkey ships no Windows builds). sha256 checked against GitHub's published digest and a local download. Linux/macOS: `system` installs (`valkey-server` on apt, `valkey` on dnf/zypper/apk/brew), like Redis. Upstream is at 9.2.1, but valkey-windows has no 9.2 build yet: bump when it does.
- **Icon**: embedded as Win32 resource 1 in both `wsv-gui.exe` and `wsv.exe`, plus VERSIONINFO (FileDescription "wsv" / "wsv command line", ProductName "wsv"). NSH's window class uses the exe's own icon (`has_own_icon()`), so the title bar/taskbar/Alt+Tab, Explorer and the Start menu shortcut all show it with no runtime code. Built with `embed-resource` 3.0.12 (Oct 2026) from an `.rc` that the shared build helper writes into `OUT_DIR`; `manifest_required()` so a missing `rc.exe` fails the build instead of silently dropping the icon. Non-Windows targets: the helper returns early. The tray icon stays the colored status dot on purpose.
- **Assets folder**: `assets/` at the repo root holds `wsv-logo.png` (moved from the root; it was untracked), `wsv.ico` (generated from the logo: centered on a transparent square, PNG frames 16–256 px) and `resources.rs` (the build-script helper, included by both crates' `build.rs` with `#[path]`). The CLI's existing `build.rs` (delay-load user32) is kept; resources are data and don't slow startup (benchmarked).

### Done

- `wsv-core/src/service/mod.rs`: `Valkey` in `ServiceKind` (COUNT 6, ALL/START/STOP orders), `startable()`, `get()`.
- `wsv-core/src/service/def.rs`: `yields_to` field, `VALKEY_CONF`, the Valkey definition, tests (`table_matches_kinds` checks `yields_to`; `redis_yields_to_valkey_on_start_all`).
- `wsv-core/src/install/mod.rs` (configure + post-install notes), `catalog.rs` (test fixture, docs), `config.rs`, `logs.rs` docs.
- `catalog/stacks.json`: `valkey` entry.
- `wsv-cli`: `cli.rs` help/env text and parse test, `stack.rs` start-all uses `startable`, `build.rs` embeds the icon, `Cargo.toml` build-dep.
- `wsv-gui`: `build.rs` (new), `Cargo.toml` build-dep, `store.rs` (Start all uses `startable`), `ui/controls.rs` (monogram "VK"), `pages/dashboard.rs` text, `tests/app.rs` (fake `valkey` flag; new `start_all_takes_valkey_over_redis`).
- `assets/` (new), root `Cargo.toml` (`embed-resource` in workspace deps), `README.md` (logo, Valkey sections, build needs the Windows SDK), `AGENTS.md`, `.env.example`.
- Outside the repo: `C:\tools\wsv-sandbox\sandbox-env.ps1` now sets `VALKEY_PATH` (else a sandbox install would hit `C:\tools\valkey`).
- Reinstalled the global `wsv` and `wsv-gui` (user approved), refreshed the icon cache (`ie4uinit -show`), relaunched `wsv-gui`.

### Verified

- `cargo fmt --check`, clippy `-D warnings` on Windows, `x86_64-unknown-linux-gnu` and `aarch64-apple-darwin`; `cargo test --workspace` (all green, incl. 27 GUI headless tests); Linux musl tests in WSL (core 145, CLI 8).
- Sandbox: `stack install valkey` (download, checksum, extract, activate), `stack start valkey` (`valkey-cli INFO`: `server_name:valkey`, `valkey_version:9.1.4`), `stack status valkey -v`, `stack start redis` while Valkey runs → clear port error, `stack start` with both installed → MySQL, Valkey, Mailpit, PHP started and Redis skipped (Nginx failed only on the user's `node.exe` holding port 80), `stack stop` stops everything; sandbox left stopped. Valkey 9.1.4 stays installed in the sandbox.
- Built exes: VersionInfo reads FileDescription "wsv" / "wsv command line"; extracted icon = the logo. The running `wsv-gui` window has class icons (big and small); the Start menu `wsv.lnk` resolves to the logo.
- `scripts/bench.ps1 -Installed`: new CLI equal to the installed one within noise (status 38.4 vs 38.6 ms).

### Follow-up: the logo inside the app

- The user pointed out the sidebar still showed the old gradient "W" square. `shell.rs` `brand()` now shows the real logo: `assets/wsv-mark.png` (203 × 108 px, 3 px per point, drawn at 68 × 36 pt), turned into a `data:image/png` URI by `wsv-gui`'s `build.rs` (a small base64 encoder, checked byte for byte against .NET's) and included with `include_str!`; NSH decodes PNG itself. The `VIOLET`/`PINK` gradient tokens are gone (unused).
- The user then found the "Web stack for Windows" tagline beside the logo ugly; without it, the app lost its context. Final: the tagline stacked **under** the logo (muted, extra-small text), with space before the MENU label. Checked in the real window (PrintWindow capture); GUI tests green; global `wsv-gui` reinstalled and relaunched.

### Still to do

- Nothing from this task. Bump Valkey when valkey-windows publishes 9.2.x.

### Notes

- The live stack has neither Redis nor Valkey installed; the user picks with `wsv stack install valkey` (or from the Versions page).
- Port 80 on this machine was held by WP Studio's `node.exe` during this session, so Nginx (live and sandbox) couldn't start; not a wsv issue.
- Windows caches icons: if an old icon shows somewhere, `ie4uinit.exe -show` refreshes it.
