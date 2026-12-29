# Agent Prompt

You are working on wsv (`C:\tools\wsv`), a local web stack manager for Windows: a CLI (`wsv`) and a desktop app (`wsv-gui`), both in Rust. The latest release is v0.4.0.

## Before you start

1. Read `AGENTS.md` (the project's rules) and `.agents/tasks/PROGRESS_HANDOFF.md` (the last session: decisions, open points, notes).
2. Run `git status` and check that no other session is working in this folder. If there are changes you didn't make, leave them alone and ask me.
3. Use PowerShell 7 (`pwsh`) only. Answer me in Indonesian; code, docs and commits stay in English.

## Tasks

In this order, each one finished (tests, docs, commit, push) before the next.

### 1. Install and uninstall from Windows PowerShell 5.1

Windows 11 ships only with Windows PowerShell 5.1, and there `scripts/install.ps1` and `scripts/uninstall.ps1` fail (`-MaximumRetryCount`, a ternary; look for more).

- The same `irm ... | iex` line must work in Windows PowerShell 5.1 and PowerShell 7, with the same result. Mind 5.1's encoding of files without a BOM, TLS, the slow progress bar of `Invoke-WebRequest`, and native commands' stderr.
- Test both scripts in both shells on a throwaway copy (AGENTS.md: Uninstalling), never on my install. `powershell.exe` is allowed for this test only.
- Then say so in the README, and tell me: the website still says PowerShell 7.

### 2. Update NSH and the other crates

Bring every crate to its newest version, majors included. As of 2026-12-29:

- **NSH 0.10.1 to 0.11.1:** `nsh-core`, `nsh-base`, `nsh-platform-windows`, `nsh-engine`, `nsh-testing` together, still with `default-features = false`. Read what changed first (https://github.com/longbridge/nsh: release notes, and the crate source in `%USERPROFILE%\.cargo\registry\src`). Look APIs up there, never by analogy. If 0.11 has something that replaces a workaround of ours, tell me before you use it.
- **`zbus-secret-service-keyring-store` 1.0.1 to 2.1.0** (Linux only): a major version. Check its features and that it still fits `keyring-core`.
- **The rest:** `cargo update` (flate2 1.2, keyring-core 1.1.1, zip 9.10.1, thiserror, tokio, uuid and others), then raise the versions in `[workspace.dependencies]` to match.
- **`ureq` stays on `~3.5`,** although 3.6.1 is out: `nsh-core` 0.11.1 still requires `~3.5.2`, and the tree must have one ureq. Check whether a newer NSH has moved.
- Check again for newer versions than these. A new transitive crate is fine, but look at what it is (`adler32furious` and `sirocco` are new in the dry run).

Do it in two commits: the small updates first, then NSH with whatever it needs. Update `AGENTS.md` and `README.md` where they name NSH 0.10 or describe something that changed.

## Checks

- fmt, clippy `-D warnings` (Windows, `x86_64-unknown-linux-gnu`, `aarch64-apple-darwin` for core and cli), all tests, and a release build.
- `cargo tree -p wsv-cli -i tokio` finds nothing; no `ring` in the CLI on Windows; no `nsh-updater` anywhere.
- Compare with v0.4.0: the size of both exes, the app's memory, and `scripts/bench.ps1`. Tell me if something got clearly worse.
- **Real window:** the app at 1920x1032, about 1150 and 800 wide, every page, and compare with v0.4.0: fonts, spacing, colors, switches, tooltips, the tray icon and its menus (Sites), the window's buttons, closing to the tray and opening again, a second launch, `--hidden`. Send me pictures. Ask me first whether the laptop is free: a window takes the focus. Use the sandbox's data and its own `WSV_GUI_APP_ID`.

## Rules that matter most here

- **My live stack:** only read-only commands against `C:/tools/*`. Ask before you start, stop or restart a live service or replace my installed wsv. Test in `C:\tools\wsv-sandbox`: dot-source `sandbox-env.ps1`, then run `D:\cargo-target\wsv\release\wsv.exe` directly.
- **Design:** the app must look as it does now. If NSH 0.11 changes a look, restore ours or ask me.
- **Releases:** don't publish without my yes. Suggest one when this is done: `main` also has MySQL 9.7 for Linux and macOS since v0.4.0.
- **When you finish:** update the handoff and this file (what is left, or "Waiting for user's instruction."), clean up, commit and push.

## Also open

- Ask me whether the app opened again by itself after the update from 0.3.5 to 0.4.0.
- The other open points are under "Still to do" in the handoff.
