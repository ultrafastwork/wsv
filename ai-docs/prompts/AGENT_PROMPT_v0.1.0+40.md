# Agent Prompt

## Instructions for Next AI Agent

> [!IMPORTANT]
> Read `AGENTS.md` first. It contains the global project rules and conventions.

> [!IMPORTANT]
> Always use PowerShell 7 (`pwsh`), never Windows PowerShell (`powershell.exe`), both in code and in commands.

> [!IMPORTANT]
> Keep every stack (Nginx, PHP, MySQL 8, Redis, Mailpit) on its newest version, and keep all crates on their latest versions, including major updates.

> [!IMPORTANT]
> **Do Phase 7b-2 (macOS).** 7b-1 (Linux) is done and committed. The user's decisions for 7b (graviola TLS everywhere, per-user XDG-style paths, php-fpm on Unix) are in the plan and the latest handoff archive. macOS can only be compile-checked here (`--target aarch64-apple-darwin`; mind C toolchains, as with Linux); the user tests on a Mac, so give them exact one-line steps. After 7b-2 comes 7c (GUI on GTK/AppKit).

> [!IMPORTANT]
> Check memory first: `Get-CimInstance Win32_PageFileUsage` must list `D:\pagefile.sys`. Windows has skipped it at boot; if it is missing, ask the user before adding it live (see the "Build output lives on D:" rule in `AGENTS.md`).

### Task: WSV in Rust: Phase 7b-2 (macOS)

WSV is a Rust Cargo workspace: a shared core (`wsv-core`), the CLI (`wsv-cli`, binary `wsv`) and the NSH desktop app (`wsv-gui`).
The top priorities are reliably managing the services, and **performance**.
Phases 0–6, 7a and 7b-1 (Linux) are done. Services are data-driven (`wsv-core/src/service/def.rs`). Redis and Mailpit are optional services. The CLI runs on Windows and Linux; the GUI is Windows-only until 7c. The global `wsv`/`wsv-gui` in `%USERPROFILE%\.cargo\bin` are the 7a build unless the user had them reinstalled.

1. Read the full plan: **`ai-docs/plans/RUST_REWRITE_PLAN.md`**. It has the decisions already made, the layout, the live-stack safety rules, the quality gates and the phases (7b is written up under Phase 7).
2. Read the latest progress handoff (`ai-docs/progress-handoffs/`, the highest-numbered archive) to see where the last session stopped, especially its disk and memory notes.
3. Do **Phase 7b-2: macOS** (written up in the plan under Phase 7):
   - `platform/macos.rs` (replace the `other.rs` stub for macOS): processes, listeners, spawning, elevation, Keychain keyring store, paths, clipboard.
   - `macos-x86_64`/`macos-aarch64` builds in `catalog/stacks.json` (static-php-cli bulk, MySQL official tarballs, Mailpit), and `system.macos` entries for Homebrew Nginx/Redis. Verify every checksum you add.
   - Keep the checks green: `cargo check`/clippy for `aarch64-apple-darwin` (and `x86_64-apple-darwin`) from Windows, next to the Windows and Linux ones.

   Before writing code, propose the design to the user in a chat confirmation dialog (crates for macOS processes/keyring, Homebrew paths, what can only be compile-checked here). Whenever something needs the user (a click, a visual check, a test on a Mac or Linux machine), say exactly what to do as ONE line to run, and ask whether it is done and how it went.
4. Work only in `C:\tools\wsv`. Test every `install`, `use`, `site create` and `site delete` in `C:\tools\wsv-sandbox\` with the env-var overrides (`C:\tools\wsv-sandbox\sandbox-env.ps1` sets them, including `REDIS_PATH`/`MAILPIT_PATH`). Never overwrite or delete the real stack under `C:/tools/{nginx,php,mysql}`, `C:/ProgramData/*`, `C:/www`, the real hosts entries or the real `wsv:mysql-root` credential without asking the user. Leave services in the state you found them. The global `wsv` runs the PHP watchdog: if you test PHP with `D:\cargo-target\release\wsv.exe`, give PHP back to the global `wsv` at the end. A nested `pwsh` inherits the sandbox variables: clear them before checking the live stack.
5. Ask the user before reinstalling the global binaries (`cargo install --path crates/<crate> --locked --target-dir D:/cargo-target`); close `wsv-gui` first.
6. Build output lives on D: (`D:/cargo-target`, set in `%USERPROFILE%\.cargo\config.toml`; see the "Build output lives on D:" rule in `AGENTS.md`). C: is still short on space and the paging file may still sit on C:. If a build fails with "paging file too small", use `-j 4`. Tell the user how much space is free, and ask before deleting anything of theirs.
7. Pass every quality gate (`cargo fmt --check`, `clippy -D warnings` for Windows, Linux and macOS targets, `cargo test`, the Linux tests in WSL, real runs, `pwsh scripts/bench.ps1 -Installed`; the CLI must stay as fast as now) before you call the phase done.
8. Tick the finished items in `RUST_REWRITE_PLAN.md`. Then follow `AGENTS.md`: update, archive and renew the handoff and prompt, update `README.md`, commit and push. Keep this prompt pointing to the plan, with the next unfinished phase (or part) as the task.
