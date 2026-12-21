# Progress Handoff

## Session: NSH 0.10, a signed self-updater, latest stacks, public repo (v0.2.0)

### Decisions (the user's)

- **Plan "Also adopt nsh-updater":** upgrade NSH 0.6.1 → 0.10.1 and every outdated crate, bump the stack catalog, `wsv stack outdated` plus a hint on the GUI's Stack page, `scripts/update-catalog.ps1`. Installing a newer stack version stays a click or command, never automatic. Add a signed self-update for wsv itself (nsh-updater, Ed25519) from public GitHub releases, installed into its own folder `%LOCALAPPDATA%\Programs\wsv`.
- **Hosting:** the public repo is `https://github.com/ultrafastwork/wsv`, with a **fresh history** (one initial commit). `contactjavas/wsv` stays private as the full-history archive (remote `archive` in this checkout).
- **License:** FSL-1.1-ALv2 (Functional Source License, Apache 2.0 after two years), in `LICENSE.md`; the MIT `LICENSE` was removed.
- **Signing key:** the secret is outside the repo in `%USERPROFILE%\.wsv-release\wsv.secret` (ACL: the user only; key id ad209303d8e05de7). Its public half is `assets/release-key.pub`. **Back it up offline**: without it, installed copies can't be updated.
- **MySQL:** add the 9.7 LTS line next to 8.4 (8.4 stays the default), but **skipped for this release**: MySQL publishes no checksums and the connection gave about 150 KB/s for 280 MB archives. 8.4.13.1 and 9.7.4(.1) are next (`update-catalog.ps1 -Stack mysql`, then `-Add mysql=9.7.4.1` and `-Add mysql=9.7.4 -Platform macos-x86_64`).

### Done

- **Crates:** NSH 0.10.1 (+ `nsh-updater` in wsv-gui only), clap 4.6, windows-sys 0.101, lzma-rust2 0.27, zip 9.10, sha2 0.11, serde/serde_json, rustls 0.23.49, rcgen, pem 4, tar, libc, getrandom 0.4.4 and others; `cargo update`. `ureq` stays 3.5.2: nsh-core pins `~3.5.2`.
- **GUI window model v2** (`lib.rs`): the root is an invisible host; `main_window()` declares `window().id("main")…`; QuitMode::Explicit, close hides, `on_reopen` and the tray call `MainWindow::show`, `--hidden` starts without opening it.
- **Freshness:** catalog schema gains per-stack `upstream` sources (`url`, `pattern` with `{version}`, `os`, `branches`, `branch_parts`); `wsv-core/src/upstream.rs` (parallel, no regex); `wsv stack outdated [stack] [--json]`; the Stack page's Versions card has a line (`freshness-<id>`).
- **Updater:** `wsv-gui/src/update.rs` (check, signature, sha256 + size, install into a `.wsv-app` folder, restart); Settings › wsv › Updates card (`updates`, `check-update`, `install-update`), sidebar "Update to vX →" (`update-available`); an outdated wsvd is restarted when the app opens.
- **Scripts:** `scripts/update-catalog.ps1` (published sha256 from PHP's releases.json and GitHub asset digests, else download + hash; saves after each bump; `-DryRun`, `-Stack`, `-Add`), `scripts/release.ps1` (build, pack, sign with `nsh update-manifest`, verify with the app's own key via the `built_release_verifies` test, `gh release create`), `scripts/install.ps1` (users: `irm …/install.ps1 | iex`).
- **Catalog:** Nginx 1.31.11; PHP 8.2.37, 8.3.38, 8.4.29, 8.5.14, 8.6.1 (default); Redis 8.12.2; Valkey 9.2.2; Mailpit 1.35.1 (5 platforms).
- **Docs:** README (install from a release, updates, keeping stacks current, releases, license).
- Version 0.1.0 → **0.2.0**.

### Verified

- fmt, clippy `-D warnings` (Windows, linux-gnu, aarch64-apple-darwin for core and CLI), `cargo tree -p wsv-cli -i tokio` empty, `cargo test --workspace`.
- Real window: opens, close hides (process stays), second launch re-shows, `--hidden`; Stack and Settings screenshots at 1920×1032, 1150 and 800: no clipping.
- Sandbox: installs of every new version, then Nginx, PHP 8.4.29, Valkey and Mailpit started and answered, stopped again; `stack outdated` reports "up to date" after.
- `release.ps1 -NoPublish`: zip 9.8 MB, `latest.json` + `.sig` verify with the embedded key.

### Still to do

- **AGENTS.md:** auto mode blocked the edit. The proposed rules (window model, catalog upstreams, release/updater process, key location, the ureq pin) are in the session's notes as `AGENTS-proposed-additions.md` and in the final report; apply them once the user approves.
- MySQL 8.4.13.1 and 9.7 LTS (see Decisions).
- Linux musl tests in WSL and the benchmarks were not rerun this session.

### Notes

- The PHP and MySQL CDNs were very slow from here (~150 KB/s). Prefer published checksums.
- `nsh update-manifest` needs an app folder: `release.ps1` writes a stand-in `entry\` with `nsh.json` (id, version, updater) and an empty `App.tsx`.
