# Progress Handoff

## Previous Session: Rust rewrite, Phase 6 cutover (2026-11-22)

### Summary

Phase 6 of `ai-docs/plans/RUST_REWRITE_PLAN.md` is done and ticked. The Rust `wsv` and `wsv-gui` are the installed commands, PHP runs under the Rust watchdog, and the Node.js code is gone from the repo. The user confirmed each machine-changing step in a dialog, and checked the installed GUI from the Start menu. No Rust logic changed beyond the catalog path, so the gates and benchmarks match Phase 5.

### What changed

- **Catalog:** `src/stacks.json` → `catalog/stacks.json` (`git mv`, content unchanged). `catalog.rs` embeds the new path; the error messages in `catalog.rs`, `versions.rs`, `install/mod.rs` and `install/download.rs` name it.
- **Installed (user's machine):**
  - `cargo install --path crates/wsv-cli --locked --target-dir target` → `%USERPROFILE%\.cargo\bin\wsv.exe`
  - `cargo install --path crates/wsv-gui --locked --target-dir target` → `%USERPROFILE%\.cargo\bin\wsv-gui.exe`
  - Start Menu shortcut `%APPDATA%\Microsoft\Windows\Start Menu\Programs\wsv.lnk` → `wsv-gui.exe`. The user chose no login item.
  - `--target-dir target` reuses the workspace's release build instead of a second copy in `%TEMP%` (low disk space).
- **PHP handover:** `wsv stack stop php` stopped Node's watchdog and workers, and `wsv stack start php` started 4 workers under `%LOCALAPPDATA%\wsv\bin\wsv-php-watchdog.exe`. No `node.exe` watchdog is left.
- **Node removed:** `pnpm remove --global wsv` (pnpm 12 lists linked packages as global dependencies; `wsv` now resolves only to `.cargo\bin\wsv.exe`). Deleted with `git rm`: `index.js`, `src/`, `package.json`, `pnpm-lock.yaml`, `pnpm-workspace.yaml`, `tsconfig.json`, `types.ts`, `.prettierrc`. Deleted `node_modules/`; a running `tsc` (TypeScript 7 server, PID 14656) held `tsc.exe` and was stopped with the user's OK.
- **Docs and scripts:**
  - `AGENTS.md`: Rust only (no Node, pnpm or clack rules or transition notes); install commands; catalog rule; archive version from `[workspace.package] version` in `Cargo.toml`; new project tree.
  - `README.md`: Rust only. Install, usage, flags, desktop app, versions and catalog, configuration (all env vars), how the stack runs, MySQL password and service, development, speed.
  - `scripts/bench.ps1`: no Node comparison; `-Installed` also times the global `wsv`.
  - `.env.example`: says where the file goes (`%LOCALAPPDATA%\wsv\.env`).
  - `.windsurfrules`: was a stale copy of the Node-era rules; now points to `AGENTS.md`.
  - `.gitignore`: dropped `coverage`.
  - Plan: Phase 6 ticked, layout updated, transition caveat marked resolved.
- Kept on purpose: the core still recognizes a `node.exe … php-watchdog.js` process, so a leftover Node watchdog is still stopped. The `vbump-and-push` skill reads "the project's equivalent manifest", so it works with `Cargo.toml`.

### Verified

- **Gates:** `cargo fmt --check`, `clippy --workspace --all-targets -D warnings`, `cargo test --workspace` (114: core 90, CLI 6, GUI 9 + 9 headless), Linux `cargo check --workspace`: all pass. `cargo tree -p wsv-cli -i tokio`: no match.
- **Real runs (installed `wsv`):** `stack list`, `site list`, `stack status` on the live stack (all running, exit 0); sandbox `stack list php` and `stack use php 8.6.0` → `8.4.28` (no backup kept, sandbox folders unchanged).
- **User:** opened `wsv` from Start; the window shows all three services running and the tray dot is green.
- **End state:** Nginx, PHP, MySQL running as at the start; PHP is now under the Rust watchdog (intended).

### Measurements

Benchmarks (hyperfine `--warmup 5`, all services up, fresh build / installed): `--version` 9.6 / 9.2 ms, `--help` 9.8 / 9.9 ms, `stack status` 27.4 / 26.9 ms, `stack list` 13.9 / 13.6 ms, `site list` 12.4 / 11.8 ms. Same as Phase 5 (9.6 / 10.6 / 26.3 / 12.9 / 12.4), within budget. `wsv.exe` 3,461,120 bytes (unchanged). Free on C: 4.2 GB.

### Notes for later

- `wsv-gui.exe` still has no icon resource (default icon in the window, taskbar and Start Menu).
- Reinstalling: close `wsv-gui` first; a PHP watchdog copy lives in `%LOCALAPPDATA%\wsv\bin`, so the installed `wsv.exe` itself isn't locked by it.
- `logs/` (ignored) still holds the old Node watchdog log; it's not used any more.

### Files Modified (Current Session)

- `catalog/stacks.json` (moved from `src/stacks.json`)
- `crates/wsv-core/src/{catalog.rs,versions.rs}`, `crates/wsv-core/src/install/{mod.rs,download.rs}`
- Deleted: `index.js`, `src/**`, `package.json`, `pnpm-lock.yaml`, `pnpm-workspace.yaml`, `tsconfig.json`, `types.ts`, `.prettierrc`
- `AGENTS.md`, `README.md`, `.env.example`, `.windsurfrules`, `.gitignore`, `scripts/bench.ps1`
- `ai-docs/plans/RUST_REWRITE_PLAN.md`, `ai-docs/prompts/AGENT_PROMPT.md`

### Changes Summary

Cutover done: the Rust CLI and desktop app are installed, PHP runs under the Rust watchdog, the Node.js implementation is removed, and the docs describe the Rust tools only. Next: Phase 7 (cross-platform + more services).
