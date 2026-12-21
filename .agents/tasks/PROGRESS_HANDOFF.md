# Progress Handoff

## Current Session: DONE (wsv-gui redesigned as Direction A, "Control room"; released as v0.3.0)

Earlier sessions: `git log -p -- .agents/tasks/PROGRESS_HANDOFF.md` (before 2026-12-21: `ai-docs/progress-handoffs/`).

### Decisions

- **Objects in the sidebar, not pages.** `store::Page` is `Overview | Service(kind) | Site(name) | NewSite | Logs | Settings`. Dashboard and the Stack/Sites pages are gone (`pages/dashboard.rs`, `pages/stack.rs` deleted); `pages/overview.rs`, `pages/service.rs`, `pages/site.rs` are new; `pages/sites.rs` keeps only the New site form (now a page).
- **One header per object** (`shell::header`): name, state pill and mono path/address at left, one violet primary at right (`header-primary`). A running job is a line in the header ("Create site x · Downloading WordPress · 0%", `id:job`) plus a 2 px ACCENT_LINE hairline under it, and a spinner on its sidebar row; nothing is inserted above the page (tested).
- **Toasts** (bottom right, `toast-<id>` around `notice-<id>`): successes go after ~4 s, errors stay with their `fix:` in a mono well with Copy and up to two remedies (`toast-<id>-retry-<svc>`, `toast-<id>-logs-<svc>`); every result also goes to the Overview's Activity (with supervisor events as "wsvd: …").
- **Responsive modes** (`shell::Mode`, one memo provided by the shell so views change only when the mode does): Wide ≥ 1200 pt (two columns, versions in the sidebar), Narrow ≥ 900 (one column, header keeps its primary plus a ⋯ menu, Start all moves into the Services card), Rail < 900 (sidebar of dots, tiles and icons).
- **⋯ menu** of a site: `nsh_base::menu` styled with `shell::menu_style` (opaque, BORDER_HOVER hairline, no shadow). `nsh_base::menu_separator` draws nothing on Windows, so `shell::menu_line` is a plain 1 pt rule.
- **Redis while Valkey runs** is idle, not a problem: its "port 6379 in use by valkey" issue is dropped (`model::services`), the row is dimmed and says "Valkey is used" (mockup A1).
- **Caption buttons:** the header keeps `max(title_bar().right, 138) + 16` pt free at its right, so Minimize's hover never touches the header's buttons (the user's report).
- The tray is unchanged (the optional site list in its menu was not built; it needs the user's yes).

### Done

- Shell: sidebar (brand, Overview, STACK with "n of m" and a row per installed service with dot, version/"yields"/"not installed" and hover Start/Stop/Restart; SITES with + and a row per site with monogram and dot; Logs, Settings with the version; "Update to vX"), shortcuts Ctrl+1, Ctrl+N, Ctrl+, , Ctrl+O, Ctrl+Shift+O.
- Overview: tally pill, Test Nginx config (its output in a toast), Start all/Stop all, New site or "Install the stack"; Services table (`svc-row-<id>`), Sites card, Activity card, empty states.
- Service page: Versions (freshness line, Install/Activate/Install only; "x is installed: activate it below" when the newer one is already here), State, MySQL root password, Configuration.
- Site page: crumb, state pill, address, WP Admin, Open site, ⋯ menu; Site card (copy address/database, open folder, PHP pin, HTTPS switch, file access), Served by, Details, Delete card (asks first).
- New site page (same ids as the old form; on success the new site opens with a toast; a fresh admin password per visit, never shown for a site that wasn't created).
- Logs and Settings restyled in the same shell.
- README's desktop-app section rewritten; comments that named Dashboard/Stack page updated.
- `tests/app.rs`: 38 headless tests (sidebar rows and dots, site page, ⋯ → Delete asks first, failed start → toast with fix: + Activity, success toast auto-dismisses, a running job doesn't move the layout, narrow window keeps every action, menu copy actions). `model.rs` gained a test for Redis yielding.

### Verified

- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, Linux (`x86_64-unknown-linux-gnu`) and macOS (`aarch64-apple-darwin`, core + CLI) clippy: clean. `cargo test --workspace`: 8 + 159 + 18 + 38 passed. `cargo tree -p wsv-cli -i tokio`: tokio isn't in the tree.
- Benchmarks (`scripts/bench.ps1`, unchanged CLI): `--version` 13.3 ms, `--help` 13.0, `stack status` 35.0, `stack list` 17.0, `site list` 14.0 (as before; status budget < 50 ms).
- Real window (release build, sandbox env, UI Automation + `PrintWindow`), kept locally in `.agents/screenshots/design-review-wsv-after/` (not in git; the commit before the `.agents` move has them under `ai-docs/design-review/wsv-after/`):
  - A1: `a1-overview-1920.png` (all stopped), `a1-overview-running-1920.png` and `-maximized.png` (5 of 6, Redis "Valkey is used"), `a1-toast-nginx-test-1920.png` (toast + Activity)
  - A2: `a2-site-1920.png`, `a2-site-menu-1920.png` (⋯ menu, composited from its `NshPopup` window; taken before the separator fix)
  - A3: `a3-overview-1000.png`, `a3-overview-1150.png`, `a3-overview-800.png` (rail); `site-1000.png`, `site-1150.png`, `site-800.png`
  - `new-site-1920.png`, `new-site-creating.png` (job in the header), `site-deleting-1920.png` (delete job in header + sidebar spinner), `service-mysql-1920.png`, `service-php-1920.png` (header gap before the caption buttons), `logs-1920.png`, `settings-1920.png`
- A sandbox site (client-shop) was created through the form (WordPress 7.2, ~4 min download) and deleted through the Delete card; the sandbox has no sites, and its services were stopped again (as found). The live stack was not touched (its MySQL kept running).

### Still to do

- MySQL 8.4.13.1 and the 9.7 LTS line are still not in the catalog.
- Optional: the tray menu's site list (ask the user first).
- UI Automation doesn't reach the ⋯ menu's items in the real window (they live in an `NshPopup` window that isn't in the UIA tree); the headless tests cover them.

### Notes

- **`site create --https` "hang"** (ANALYSIS.md): trusting the local CA adds it to Current User > Root, and Windows asks with a modal Security Warning. The agent's shell runs in a job whose windows stay hidden (the GUI's window did too), so that prompt was invisible and the command waited for a Yes. Not a wsv bug; run such commands from the app's terminal panel (outside the job) when testing.
- **Driving the real window:** start `wsv-gui` from the app's terminal panel (`run_in_terminal`), not the agent's shell (its windows never show). Find the main window as the *visible* `NshWindow` of the process (the hidden app host is also an `NshWindow`, sometimes larger). After a resize, wait for the UIA tree before looking ids up. Menus are separate `NshPopup` windows: `PrintWindow` them too and composite, trimming the pure-black margin.
- While someone else uses the screen, park the window off-screen with `SW_SHOWNOACTIVATE`; but the app stops presenting while it isn't visible, so captures there can come out black.
- Disk cleanup: `cargo clean --profile dev` freed 11.4 GiB, plus the Linux/macOS clippy target folders. Free space after: C: 16.1 GB, D: 65.7 GB (before the release build).

### Follow-up (same day)

- `ai-docs/` moved into `.agents/`: `plans/`, `prompts/`, `tasks/` (this handoff), `analysis/` (design review + mockups, research, the db-client notes from the misspelled `anaysis/`). Screenshots go to `.agents/screenshots/` (git-ignored). The 128 archived handoff/prompt copies were deleted: git history is the archive.
