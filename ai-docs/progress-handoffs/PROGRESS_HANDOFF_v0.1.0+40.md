# Progress Handoff

## Current Session: Phase 7b-1 (Linux), DONE (2026-11-22)

Two sittings: the first ran out of commit memory before its quality gates; this one finished, verified and committed it.

### Decisions (the user's, via dialog)

- 7b split: **7b-1 = Linux** (done), 7b-2 = macOS (compile-checked here, user tests on a Mac), 7c = GUI on GTK/AppKit.
- TLS crypto: **graviola everywhere** (`rustls-graviola` 0.4.0, pure Rust, replaces ring, whose last release is 2025-03). Set per ureq agent (`unversioned_rustls_crypto_provider`), nothing process-wide.
- Unix paths: **per-user XDG**: stacks `~/.local/share/wsv/<stack>`, config `~/.config/wsv/<stack>`, sites `~/www`, data dir `~/.local/share/wsv`.
- PHP on Unix: **php-fpm** (static-php-cli has no php-cgi builds). Windows keeps php-cgi + watchdog. `platform::PHP_FPM`.

### Done (code)

- **Catalog schema 2** (`catalog.rs`, `catalog/stacks.json`): `"schema": 2`; each version has `builds` per platform (`windows-x86_64`, `linux-x86_64`, `linux-aarch64`, `macos-*`); a build is one archive or a list (extracted into one folder); stack-level `system.{linux,macos}` = `{paths, version_args, packages, copy:[{from,to,optional}], dirs}`. Default falls back to the newest release with a build for this platform. Linux entries: PHP 8.5.8 and 8.4.23 (static-php-cli **bulk**), MySQL 8.4.13 (x86_64 `glibc2.28-minimal`, aarch64 full; MD5s match MySQL's), Mailpit 1.34.0, Nginx and Redis as `system` (apt). static-php publishes no checksums: those hashes come from HTTPS downloads.
- **Archives** (`install/archive.rs`): zip, `.tar.gz`, `.tar.xz` (magic-byte sniffing), Unix modes minus setuid/setgid/sticky, only relative in-tree symlinks (created last), hard links copied, several archives merged.
- **System installs** (`install/system.rs`): `install --system`, or automatic when no build exists; hint with the package-manager command when the program is missing.
- **Platform**: `platform/unix.rs`, `platform/linux.rs` (`/proc` processes and listeners, setsid spawning, sudo/pkexec, Secret Service keyring without tokio, `low_port_problem`, `alias_renamed_library` for `libaio.so.1t64`). `other.rs` remains the macOS stub. Another user's process is foreign (`other_user`).
- **Services**: `service/php_fpm.rs`; Nginx always runs with `-p <install>/`; default `nginx.conf` for system copies; MySQL install checks that `mysqld`/`mysql` load.
- **This sitting's fix**: `Nginx::test_config` (`service/nginx.rs`) now reports a low-port bind failure (`nginx -t` → `(13: Permission denied)`) as "Nginx may not listen on port 80 as this user" with the `setcap`/`sysctl` hint, instead of "configuration is invalid / fix the file".
- `fsutil::copy_dir` copies symlinks. GUI is `cfg(target_os = "windows")` until 7c. CLI: `stack install --system`, "from the system" in `stack list`.
- Docs: README Linux section (+ `libncurses6`), AGENTS.md (Linux clippy/musl commands, cross-platform rule, page-file note), plan (7b split, 7b-1 ticked, 7b-2 and 7c written, TLS row).

### Verified

- `cargo fmt --check`, clippy `-D warnings` for Windows and `x86_64-unknown-linux-gnu`, `cargo test --workspace` on Windows (core 107, CLI 6, GUI 10 + 10).
- Linux musl test binaries in WSL Ubuntu 26.04: core 103, CLI 6.
- WSL real runs (musl release build in `~/.local/bin/wsv`): status/list; nginx start → correct port-80 hint; Redis start, SET/GET on 127.0.0.1, restart, stop; MySQL start (127.0.0.1:3306/33060), query, stop; the user ran `setcap` + `stack start` + `site create wsvtest -y` + curl + `site delete` + `stack stop`: all OK, `/etc/hosts` clean, everything stopped. WSL MySQL root password is now `wsvtest` (disposable test data).
- Windows: live `stack status` (all three running, managed); sandbox `install mailpit --force` over HTTPS (graviola, checksum verified, zip), `use php 8.6.0` and back to 8.4.28; backup removed.
- Bench (`-Installed`, new vs global 7a): `--version` 11.3/11.9 ms, `--help` 10.9/11.6, `stack status` 32.8/32.5, `stack list` 14.3/14.7, `site list` 11.8/12.4: as fast.
- Sizes: `wsv.exe` 4.83 MB (was 3.34 MB: tar/xz + graviola), Linux musl `wsv` 6.9 MB.

### Machine notes

- The D: paging file (`D:\pagefile.sys 16384 32768` in the registry; C: 2048 fixed) is **not created at boot** (skipped silently on two reboots). It was added live with `ntdll!NtCreatePagingFile` from an elevated pwsh: commit limit 14.8 → 30.8 GB. After a reboot, check `Get-CimInstance Win32_PageFileUsage`.
- `D:\wsv-scratch\downloads` (1.1 GB, downloads hashed for the catalog) is still there: the agent's delete was blocked; the user can remove it.
- The global `wsv`/`wsv-gui` are still the 7a build (not reinstalled).
- WSL: distro nginx/redis are disabled (`sudo systemctl enable --now nginx redis-server` restores them); wsv's nginx has `cap_net_bind_service`.

### Next

Phase 7b-2 (macOS); see the plan.
