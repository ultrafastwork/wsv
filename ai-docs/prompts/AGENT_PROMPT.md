# Agent Prompt

## Instructions for Next AI Agent

> [!IMPORTANT]
> Read `AGENTS.md` first. It contains the global project rules and conventions.

> [!IMPORTANT]
> Always use PowerShell 7 (`pwsh`), never Windows PowerShell (`powershell.exe`), both in code and in commands.

> [!IMPORTANT]
> Keep every stack (Nginx, PHP, MySQL 8, Redis, Valkey, Mailpit) on its newest version, and keep all crates on their latest versions, including major updates.

## The task: redesign `wsv-gui` as Direction A, "Control room"

The last session (`PROGRESS_HANDOFF_v0.2.0+64.md`) compared the WSV desktop app with WordPress Studio and proposed three redesigns. **The user chose Direction A.** Build it, end to end, autonomously: the app must keep working after every step.

### Sources (read these first)

- **The mockup (the target):** https://claude.ai/artifact/NGfDo2D9aZsBKo5VZbBLAx. Its source is `ai-docs/design-review/mockups/direction-a.html` with `ink.css` (open it in the browser pane; every frame is drawn at real size, 1920×1032 or 1000×800, then scaled to fit). Frames: **A1** Overview, **A2** site `client-shop` with its ⋯ menu open, **A3** Overview at 1000×800.
- The other two directions, for reference only: B https://claude.ai/artifact/JA2cjLRAEdhjFftiQEzEJj, C https://claude.ai/artifact/Kt8tCcxqGasDVP9tsUGkR5.
- **The analysis:** `ai-docs/design-review/ANALYSIS.md`: the lists **Keep from WSV**, **Adopt from Studio**, **Drop or fix** are requirements too, as are §7 (NSH APIs verified) and §8 (ink checks).
- **Today's app:** `ai-docs/design-review/wsv/wsv-*.png` (e.g. `wsv-01-dashboard-1920`, `wsv-11-dashboard-job-progress-1920`, `wsv-20-dashboard-after-stop-no-feedback-1920`, `wsv-27-dashboard-error-notice-1920`, `wsv-23`/`24`/`25` for Sites). **Studio:** `ai-docs/design-review/studio/studio-*.png` (`studio-01` sidebar with sites, `studio-02` error toast, `studio-03` site ⋯ menu, `studio-04` site header).

### The idea

The sidebar lists the **things you manage**, not pages: a **Stack** group (one row per service, with status dot and version) and a **Sites** group (one row per site, with tile and dot). Each object opens in the content area with a **context header**: name and state at left, **one** violet primary at right. **Overview** replaces Dashboard. **Logs** and **Settings** move to the sidebar footer. Results and errors arrive as **toasts** (bottom right) instead of notices that push the page; job progress no longer shifts the layout.

### Ink rules (unchanged, check every screen)

Near-black surfaces and hairlines from `ui/theme.rs`; **one** violet accent (`ACCENT` fill for the single primary per view, `ACCENT_LINE` for focus/selection, `ACCENT_TEXT` for tags); the gradient **only** on the brand mark; **no shadows**: overlays (menu, toast) are opaque `CONTROL`/`SURFACE` fills with a `BORDER_HOVER` (#333) hairline; states use `OK`/`WARN`/`BAD`/`IDLE`; versions, ports, paths and commands in the mono font.

### Spacing and size tokens (from the mockup; put them in `ui/theme.rs` as named constants)

| Token | Value |
|---|---|
| Sidebar width | 248 (today 232); 212 under 1200 px wide; dots/tiles only (~64) under 900 px |
| Sidebar padding | 0 10 12; brand row 56 high |
| Sidebar row | 34 high, radius 6, gap 10, padding 0 8, text 14; selected = `SELECTED` fill + `TEXT` |
| Group label | 12 px semibold `TEXT_FAINT`, padding 14 8 6, right side: count or a + icon button (20) |
| Row meta (version) | mono 12 `TEXT_FAINT`; hidden under 1200 px |
| Context header | 52 high (at least the title-bar height from `title_bar()`), bottom hairline, padding 0 20, right side keeps room for the system caption buttons (~136) and is the drag area |
| Content body | padding 24 32 (20 24 narrow); Overview max width 1440, detail pages 1240, centered |
| Columns | Overview 1.55fr : 1fr, gap 20; site page 1.4fr : 1fr, gap 20; one column under 1200 px |
| Card | `SURFACE`, `BORDER` hairline, radius 8; header 14 16 with a hairline under it; rows 11–13 16 with hairlines between |
| Buttons | 32 high, padding 0 12, radius 6, text 13 medium; small 26; icon button 28 |
| Pills | 22 high, radius 11, 12 px; state tint at 6% fill + 30% border |
| Toast | 420 wide (460 with a `fix:` well), 24 from the bottom-right, padding 12 14, auto-dismiss success after ~4 s, errors stay |
| Menu | 248 wide, padding 5, item 30 high, separators as hairlines, key hints as `kbd` |

### Page by page

**Shell (`shell.rs`).**
- Sidebar: brand (unchanged mark), **Overview** row, **STACK** group (count `n of m`), a row per service in `ServiceKind::ALL` order that is installed or optional-not-installed (Mailpit shows a ring dot and "not installed"; Redis shows "yields" when Valkey is used), **SITES** group with a + (opens the new-site form) and a row per site (monogram tile, name, dot: OK when Nginx and its PHP run, IDLE otherwise, WARN when its PHP version is stopped or missing). Footer: Logs, Settings (with the app version as meta), and the existing "Update to vX" row when an update is available.
- Row hover (and the selected service row) shows restart/stop (or start) icon buttons instead of the version.
- Content: context header, then the page in the scroll area, then a toast stack anchored bottom-right. Remove `job_bar` above the page: a running job shows **inline** where it was started (the row or button spins, the header shows a small "Installing PHP 8.5.1 · 62%" line with a 2 px `ACCENT_LINE` progress hairline at the header's bottom edge) so nothing reflows.
- Keyboard: `Ctrl+1` Overview, `Ctrl+O` open the selected site, `Ctrl+N` new site, `Ctrl+,` Settings (ambient `on_key`, `nsh_core` ambient.rs).

**Overview (replaces `pages/dashboard.rs`).** Header: "Overview", tally pill (`4 of 6 running`), ghost "Test Nginx config", "Stop all" (or "Start all" when nothing runs), primary **New site**. Left: **Services** card, a table (dot, name, version, ports, up time, actions: open for Nginx, restart, stop; Start/Install for stopped/not installed), footer row with the supervisor state and the root folders. Right: **Sites** card (tile, name, address in mono, type pill, open icon), **Activity** card (the last ~8 results of jobs and supervisor events, time in mono; this replaces the scrollback of notices). Empty states: no sites → a one-line explanation and "New site"; nothing installed → "Install the stack" primary that runs `stack install`.

**Service page (replaces the Stack page's one-service view in `pages/stack.rs`).** Selected by its sidebar row. Header: tile + name, state pill, the active folder in mono, buttons Config (opens the config file), Restart, Stop/Start; no violet primary unless the service is stopped (then **Start** is the primary) or not installed (**Install**). Body: the existing cards of the Stack page (state, the service's own settings, config files, Versions with the freshness line), restyled with the tokens above.

**Site page (new; from `pages/sites.rs` Details).** Selected by its sidebar row. Header: `Sites /` crumb + name, state pill, address in mono, WP Admin, primary **Open site**, ⋯ menu (`nsh_base::Menu`/`ContextMenu`): Open site (Ctrl O), WP Admin (Ctrl Shift O), Open in VS Code, Open folder, Copy database credentials, separator, Site logs, Delete site… (in `BAD`). Left card **Site**: Address (copy), Folder (Open), Database (copy), PHP (segmented 8.2/8.3/8.4/8.5 from the installed versions; today's `php-<site>` panel), HTTPS (toggle; today's `https-<site>`), Access (Change). Right: **Served by** card (Nginx/PHP/MySQL rows with dots and Config/Logs links into their service pages), a **Delete site** card with a `BAD`-tinted hairline (the confirmation stays as today: `delete-<site>` asks first).

**Sites list and New site (`pages/sites.rs`).** The Sites group's + and the Overview's New site open the existing new-site form as a page in the content area (same fields and test ids: `site-name`, `access-*`, `site-path`, `pick-folder`, `advanced`, `start-*`, `admin-password`, `wp-*`, `php-*`, `create-site`, `cancel-create`), restyled. On success, select the new site and toast "Site <name> created". Don't show a generated admin password for a site that was never created (`wsv-15` shows one).

**Logs and Settings (`pages/logs.rs`, `pages/settings.rs`).** Same content, restyled with a context header; Logs opens on the service whose Logs link was clicked.

**Toasts (replace `notices`).** `nsh_base` `ToastStack`/`ToastManager` (in `toast/`), or a small stack of our own in a fixed `overlay()` if their look can't be made ink. Success: check icon in `OK`, title, one muted line, auto-dismiss. Error: `BAD` hairline, the message, the `fix:` command in a mono well with a copy button, and up to two actions (e.g. "Stop Redis and retry", "Valkey logs"). Every result also goes into Activity. Keep `notice-{id}` as the toast's test id and its Dismiss button.

**Tray (`tray.rs`).** Unchanged menu. Add the site list under "Open wsv" only if it stays short (optional, ask the user first).

### Files

- `src/store.rs`: replace `Page` with a selection: `Overview`, `Service(ServiceKind)`, `Site(String)`, `NewSite`, `Logs`, `Settings` (fold `focus` into it). Load the sites list into the store (`sites: Signal<Vec<SiteSummary>>`, refreshed with `changes`) so the sidebar and Overview share it. Add `activity: Signal<Vec<Event>>` (bounded). Turn `notices` into toasts (keep the type; add auto-dismiss for success).
- `src/shell.rs`: sidebar groups and rows, context header (replaces `drag_strip` as the drag area), toast stack, no `job_bar`.
- `src/pages/`: `overview.rs` (new, replaces `dashboard.rs`), `service.rs` (from `stack.rs`), `site.rs` (new, from the Details part of `sites.rs`), `sites.rs` keeps the form, `logs.rs`, `settings.rs`; update `mod.rs`.
- `src/ui/controls.rs` and `src/ui/theme.rs`: the tokens above, `sidebar_row`, `group_label`, `context_header`, `toast`, `kv_row`, `segmented` for PHP; icons stay glyphs (`icon(glyph, …)`): map the mockup's icons to the same icon font.
- `src/tray.rs`: only if the user agrees to the optional site list.
- `tests/app.rs`: update and add tests (below).

### Order of work (each step builds, passes the tests, and leaves the app usable)

1. Tokens and new controls in `ui/` (no visible change yet).
2. Store: the selection enum mapped onto the current pages (Overview = Dashboard, Service = Stack with focus), the shared sites list, activity. Keep every test id.
3. Sidebar: groups and rows (stack, sites), footer; the old nav ids keep working as aliases until the tests move (`nav-dashboard` → Overview row, `nav-stack` → first service).
4. Context header and the drag area; remove the hero card from pages.
5. Toasts + Activity; remove `notices` and `job_bar`; inline job progress.
6. Overview page.
7. Service page.
8. Site page with the ⋯ menu; move Details/HTTPS/PHP there; the Sites page becomes the new-site form.
9. Responsive rules (1200 and 900 px breakpoints), keyboard shortcuts.
10. Restyle Logs and Settings. Remove dead code.

### Test ids (UI Automation AutomationIds)

Keep all existing ids (listed in the handoff `+64` and used in `tests/app.rs`). New: `side-overview`, `side-svc-<id>`, `side-site-<name>`, `side-new-site`, `side-logs`, `side-settings`, `header-primary`, `site-menu` (the ⋯ button) and `site-menu-<action>`, `toast-<id>` (alias of `notice-<id>`), `activity`, `svc-row-<id>` with `start-<id>`/`stop-<id>`/`restart-<id>`/`open-<id>`/`install-<id>` inside.

### Testing

- **Headless** (`crates/wsv-gui/tests/app.rs`, fake backend): keep every current test green (move ids, not behavior), and add: the sidebar shows a row per installed service and per site with the right dot; selecting a site opens its page; ⋯ → Delete asks first; a failed start shows a toast with its `fix:` and an Activity entry; success toasts auto-dismiss; a running job doesn't change the page's layout (no inserted element above the page).
- **Real window:** build `D:\cargo-target\release\wsv-gui.exe`, run it with the sandbox (`C:\tools\wsv-sandbox\sandbox-env.ps1`; create a test site there, delete it after), drive it through UI Automation by the ids above, and image it with `PrintWindow` only (never the screen) at **1920×1032 maximized** and at **1000×800**, plus ~1150 and ~800 wide. Compare each against the mockup frames A1, A2, A3 side by side, and refine until they match (spacing, alignment, one primary, no clipping). Save the final shots in `ai-docs/design-review/wsv-after/` and cite them in the handoff.
- Live stack: read-only and start/stop only; leave services as you found them.

### Permissions

When something needs the user (a permission prompt, a UAC prompt, replacing the installed app, an action that only they can take): **ask in a chat confirmation dialog**, saying exactly what to approve or do and why, then wait. Don't skip the step, don't switch to a lesser method, and don't leave it as a "manual step" in a footnote. **Never approve permission prompts yourself** or work around them. After the user confirms, check that it worked (e.g. a test screenshot), then continue on your own.

### Done when

- The AGENTS.md quality gates pass: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` (and the Linux/macOS checks for core and CLI), `cargo test --workspace`, `cargo tree -p wsv-cli -i tokio` empty, real runs, benchmarks unchanged.
- The screenshots match the mockup at both widths.
- `wsv-gui` is **reinstalled** for the user: ask first (a running `wsv-gui` or the PHP watchdog may hold the binaries), then either install the new build into `%LOCALAPPDATA%\Programs\wsv` or bump the version and publish a release (`scripts/release.ps1`) so the updater installs it; ask the user which.
- README (screenshots/description of the GUI) is updated, the handoff is written and archived, the work is committed and pushed.

### Also open (from earlier sessions)

- MySQL 8.4.13.1 and the 9.7 LTS line are not in the catalog yet (slow MySQL CDN).
- Seen in the review: `wsv site create … --https` hung for 5+ minutes in the sandbox with no child process (ANALYSIS.md, "Bugs noticed"); reproduce and fix it, or report it, before you rely on HTTPS site creation in tests.
