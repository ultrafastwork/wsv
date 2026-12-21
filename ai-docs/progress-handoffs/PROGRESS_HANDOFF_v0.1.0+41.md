# Progress Handoff

## Current Session: Phase 7b-2 (macOS), DONE (2026-11-22), verified on GitHub's macOS runners

### Decisions (the user's, via dialog)

- **Nginx as root on macOS**: macOS allows unprivileged binds below 1024 only on the wildcard address, not on `127.0.0.1:80` (the plan's old note was wrong). The Nginx master runs as root through `sudo` (terminal) or the macOS password dialog (`osascript ... with administrator privileges`); workers run as the user (`-g "user <me> <group>;"`).
- **`.local` on macOS**: sites get `127.0.0.1` **and** `::1` hosts entries, and the server block also has `listen [::1]:80;` (mDNS otherwise delays lookups ~5 s).

### Done (code)

- `platform/macos.rs` (new): processes via `proc_listallpids` + `PROC_PIDT_SHORTBSDINFO` (readable for any user) + `proc_pidpath`; start time via `PROC_PIDTBSDINFO` (own processes); command lines via `KERN_PROCARGS2`; listeners via `PROC_PIDLISTFDS` + `PROC_PIDFDSOCKETINFO` with a hand-written `socket_fdinfo` (const asserts: size 792, offsets from XNU `proc_info.h`); login keychain (`apple-native-keyring-store` 1.0.2, `keychain` feature; no modifiers, so the target override doesn't apply, as on Linux); `pbcopy`; `osascript` dialog with shell + AppleScript quoting; launchd not inspected.
- `platform/unix.rs`: `root_command` (sudo with a reason prompt, else the OS dialog), `run_elevated` built on it, `kill_as_root`, `user_and_group` (honors `SUDO_UID`), `pipe_to`; the Linux clipboard tools and pkexec moved to `linux.rs`. `mod.rs`: `LOOPBACK_LOW_PORTS_NEED_ROOT`, `OTHER_USERS_SOCKETS_HIDDEN`, `HOSTS_IPV6_LOOPBACK` (all true on macOS only). Windows/`other` stubs.
- `process::listeners()`: platform sockets + (macOS) loopback connect probes of service ports not seen; used by `Snapshot`, `port_listening`, the generic services.
- `service/nginx.rs`: root mode (`run` through `root_command` for `-t`, start, `-s reload|quit`; log files pre-created as the user; PID from `logs/nginx.pid`; SIGKILL fallback through sudo). `nginx_conf.rs`: `has_user_directive`, `ServerBlock.listen_v6`.
- `hosts.rs`: address list per platform; add only missing lines, remove from all loopback lines; pure `*_in` functions tested with both lists.
- Catalog: PHP 8.5.8/8.4.23 `macos-x86_64`/`macos-aarch64` (static-php bulk; no published sums, hashed from HTTPS downloads); MySQL 8.4.13 `macos-aarch64` (MD5 = Oracle's), **8.4.11 `macos-x86_64` only** (Oracle's last Intel build; MD5 = archive's); Mailpit 1.34.0 darwin (= GitHub digests); `system.macos` Nginx/Redis (Homebrew, `{prefix}` placeholder in `copy` sources → `/opt/homebrew` or `/usr/local`, validated).
- Docs: README macOS section and binary size, AGENTS.md (layout, macOS clippy command, cross-platform rule), plan (7b-2 ticked).

### Verified

- `cargo fmt --check`; clippy `-D warnings` for Windows (workspace), `x86_64-unknown-linux-gnu` (workspace), `aarch64-apple-darwin` and `x86_64-apple-darwin` (core + CLI).
- `cargo test --workspace` on Windows: core 110, CLI 6, GUI 10 + 10. Linux musl tests in WSL: core 106, CLI 6.
- Windows real runs: live `stack status`/`list mysql` (all three running, untouched); sandbox MySQL start, `site create wsvmactest -y --skip-install` (IPv4-only entry and block as before), `site delete`, MySQL stop; sandbox hosts clean.
- Bench (`-Installed`, new/global 7a): `--version` 11.1/13.3 ms, `--help` 12.7/13.3, `stack status` 31.3/30.4, `stack list` 13.1/14.4, `site list` 12.9/13.5. `wsv.exe` 4.84 MB.
- **macOS, verified in CI** (the user has no Mac; `.github/workflows/macos.yml`, runs on pushes that touch code/catalog or by hand; private repo, so macOS minutes count 10x): run 45041309321 green on `macos-15` (Apple silicon: MySQL 8.4.13, Homebrew Nginx 1.31.8, Redis 8.10.3) and `macos-15-intel` (MySQL 8.4.11, Nginx 1.31.4, Redis 8.10.1): install, MySQL init, `stack start` (Nginx master as root via `sudo -n`, `-g user runner staff;`, seen as managed), status of all five, curl 127.0.0.1, `site create` with 127.0.0.1 + ::1 entries and `listen [::1]:80`, WordPress answering on mactest.local, restart, `site delete` (hosts clean), `stack stop`; unit tests core 106, CLI 6.
- The first CI run found a bug, fixed: the macOS short process name holds 15 characters (`wsv-php-watchdog` and long names were missed). Also: without a terminal, `root_command` uses `sudo -n` when sudo needs no password, before the dialog; the Intel image shipped Rust 1.98, so the workflow runs `rustup update stable`.

### Mac test

Done in CI (above). To test on a real Mac later: `cargo install --path crates/wsv-cli --locked && brew install nginx redis`, then the steps in `.github/workflows/macos.yml`.

### Notes

- `D:\wsv-scratch\macos` (≈ 510 MB, downloads hashed for the catalog) and `D:\wsv-scratch\downloads` (1.1 GB, from 7b-1) can be deleted.
- Rust targets `aarch64-apple-darwin` and `x86_64-apple-darwin` are installed.
- Latent (Linux, not changed): Nginx is spawned without `daemon off`, so the PID wsv reports after start is the short-lived parent; status is unaffected (it reads processes).
- The global `wsv`/`wsv-gui` are still the 7a build (not reinstalled).
- **Phase 7c (GUI on Linux/macOS) is intentionally on hold** (the user's decision): the user only uses a Windows laptop now, so `wsv-gui` stays Windows-only. Recorded in the plan, AGENTS.md, README and the prompt.
