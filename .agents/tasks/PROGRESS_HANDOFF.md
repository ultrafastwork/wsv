# Progress Handoff

## Current Session: DONE (MySQL 8.4.13.1 in the catalog; released as v0.3.2)

Earlier sessions: `git log -p -- .agents/tasks/PROGRESS_HANDOFF.md`.

### Done

- `catalog/stacks.json`: MySQL 8.4.13 → **8.4.13.1**, the new default, for `windows-x86_64`, `linux-x86_64`, `linux-aarch64` and `macos-aarch64` (`scripts/update-catalog.ps1 -Stack mysql`; the SHA-256s were computed from the downloads from `cdn.mysql.com`). `macos-x86_64` stays on 8.4.11, Oracle's last Intel build.
- `catalog.rs`: the test for the embedded MySQL versions expects 8.4.13.1.
- A dry run over all stacks (2026-12-28) found every other listed branch on its newest upstream patch.

### Verified

- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`: clean. `cargo test --workspace`: 8 + 159 + 19 + 39 passed. Only catalog data and a test changed, so no Linux/macOS clippy or benchmarks were run.
- Sandbox, Windows build: upgraded 8.4.13 → 8.4.13.1 with `wsv stack install mysql --version 8.4.13.1` (checksum verified), started it, and a row written before the upgrade was still there. `my.ini` was kept; `status`, `list` and `outdated` report 8.4.13.1.
- Not run: the Linux and macOS builds (only downloaded and hashed).

### Still to do

- Released as **v0.3.2** (`scripts/release.ps1`, tried with `-NoPublish` first). The user's installed wsv was 0.3.0 at the time and has to be updated in Settings > Updates; their live MySQL in `C:\tools\mysql` was not touched and can then be upgraded.
- Not in the catalog: the MySQL 9.7 LTS line (newest 9.7.4.1; its Windows build exists upstream).
- Optional: the tray's site list (ask first); download updates in the background; "Skip this version"; `wsv self-update` for CLI-only users; an uninstaller.
- Not checked by hand since v0.3.1: the tray's update entry and tooltip, and clicking the update notification.

### Notes

- MySQL 8.4.13.1 reports itself as `8.4.13` in `SELECT VERSION()` and `mysqld --version`. The fourth part shows only in the exe's file version and `docs/INFO_SRC`. wsv reads its own `.wsv-version` marker, so it isn't affected.
- `C:\tools\wsv-sandbox\sandbox-env.ps1` still calls `D:\cargo-target\release\wsv.exe`, which no longer exists. Dot-source it for the environment and run `D:\cargo-target\wsv\release\wsv.exe` directly.
- `cdn.mysql.com` was slow (0.2–0.5 MB/s); all four MySQL builds are about 1.3 GB. To test in the sandbox, stop MySQL first: an install refuses while it runs.
- Disk cleanup: the sandbox's upgrade backup and the marker database were removed; sandbox MySQL is stopped. The dev build was kept.
- Free space after: C: 45.3 GB, D: 97.6 GB.
