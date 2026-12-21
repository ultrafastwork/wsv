# Progress Handoff

## Session: GUI design overhaul (2026-11-22)

The user found the GUI "not modern" and asked for a native redesign in a dark-purple/dark-pink multi-gradient. Mid-session they refined it: **no box shadows or outlines; simple, calm, modern**, and **no gradients on buttons** (saved to memory). Gradients stay only on mood surfaces: the window backdrop, the dashboard summary panel, the brand and service tiles, the active version row.

### Decisions

- Dark only: `Root::appearance(Appearance::Dark)` (`wsv_gui::APPEARANCE`), so the title bar buttons, scroll bars and menus follow. Every palette color is one value for both appearances (`ui/theme.rs`).
- Palette: backdrop gradient deep purple `#1d0b3b` → near black `#0c0818` → deep pink `#2e0a2c`; accent violet → pink. NSH's shadcn tokens get the same palette (`ui::theme::tokens()`, passed to `Root::tokens`; a unit test checks the theme JSON reads whole).
- No borders, no shadows: surfaces are white tints (`GLASS`, `GLASS_HOVER`, `GLASS_STRONG`) and dark `WELL`s; separation by tint and spacing. The only outline left is the keyboard focus ring (`focus_visible`, accessibility).
- Hidden system title bar (`TitleBarStyle::Hidden`, 40 pt) set in `main.rs`: the gradient reaches the top edge; Windows 11 caption buttons and snap layouts stay (NSH draws them). A `window_drag` strip over the content and the sidebar brand move the window. Tests have no title bar (height 0), so the strip renders nothing there.
- Icons: Windows 11's `Segoe Fluent Icons` font (`ui::icons`), wrapped with `accessibility_elements_hidden` so screen readers read labels only.

### Done

- `ui/theme.rs`: new palette + `tokens()` + `APPEARANCE`; tray colors follow it.
- `ui/controls.rs`: borderless solid buttons (`Primary` violet, `Secondary` glass, `Danger` tint, new `Ghost`), `ibtn` (icon + label), `tab`/`segmented`, `hero`, `section`, `status_pill`, `tile`/`monogram`, `well`, `icon`; restyled `field`, `check`, `card`, `badge`, `heading`.
- `shell.rs`: gradient backdrop with a second soft light layer, sidebar with brand tile, icon nav and an "N/M running" footer, drag strip, job bar with a solid progress bar, toast notices with tone icon.
- Pages: dashboard summary panel ("All 3 services running", `model::tally`/`tally_label` with a unit test) + responsive grid (`repeat(auto-fit, minmax(330px, 1fr))`) of service cards with actions pinned to the bottom; Logs as segmented controls (file tabs only when a service has 2+ files) and a taller well; Versions with lit active row and neutral "active: none"; Sites with header action, monogram rows, tinted delete confirmation, empty state.
- Headless tests now start the app with the real tokens and appearance. All test ids and asserted texts are unchanged.
- README: describes the look; fixed a duplicated sentence in the Dashboard bullet.

### Verified

- `cargo fmt --check`, `cargo clippy --workspace --all-targets -D warnings`, `cargo test --workspace` (incl. 10 headless UI tests): all green.
- Real window (release build from `D:\cargo-target`, read-only against the live stack): captured every page via `PrintWindow` and drove nav through UI Automation. Gradients, icons and caption buttons render.
- Benchmarks not run: only `wsv-gui` changed; the CLI path is untouched.

### Still to do

- The global `wsv-gui` in `%USERPROFILE%\.cargo\bin` is still the old look until the user agrees to reinstall it (`cargo install --path crates/wsv-gui --locked --target-dir D:/cargo-target`, close `wsv-gui` first).
- Further design tweaks as the user reviews it.

### Notes

- Window capture helpers lived in the session scratchpad: `PrintWindow(hwnd, dc, 2)` from pwsh with `Add-Type` declaring only the P/Invokes (use `System.Drawing` from PowerShell itself; referencing it from C# in pwsh 7 fails), and UIA `InvokePattern` by AutomationId to switch pages.
