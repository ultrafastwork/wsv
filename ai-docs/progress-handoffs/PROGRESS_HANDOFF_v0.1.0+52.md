# Progress Handoff

## Current Session: GUI theme "ink" (option D) — DONE

The previous session (WP Studio parity, group 5: PHP version per site) is archived in `PROGRESS_HANDOFF_v0.1.0+51.md`.

### Decisions

- The purple/pink "aurora" look felt too colorful. Four dark directions were mocked up on a Claude design canvas (A graphite tints, B Supabase-like hairlines, C plum glow, D = B darker); the user chose **D**.
- D replaces the 2026-11-22 rule "no borders": surfaces are near-black neutrals told apart by a slightly lighter fill **and a 1px hairline**. Still no shadows. One violet accent; the purple → pink gradient survives only on the "w" brand mark.

### Done

- `crates/wsv-gui/src/ui/theme.rs`: new palette. Surfaces WELL #050505, BG #070707, FIELD #0a0a0a, SIDEBAR #0b0b0b, SURFACE #0d0d0d, CONTROL #111111, SURFACE_HOVER #121212, RAISED #141414, SELECTED #171717, CONTROL_HOVER #1a1a1a; hairlines BORDER #1b1b1b, BORDER_STRONG #242424, BORDER_HOVER #333333; accent ACCENT #5b21b6, ACCENT_HOVER #6d28d9, ACCENT_LINE #7c3aed, ACCENT_TEXT #c4b5fd; text #e8e8e8 / #9a9a9a / #7a7a7a; OK #3ecf8e (tray dot too). GLASS*, BG_FROM/VIA/TO, INDIGO/PURPLE/FUCHSIA/ROSE removed. NSH shadcn tokens match; radius 8px.
- `ui/controls.rs`: radii 6 (controls) / 8 (cards); buttons 32 px with hairlines (Primary solid violet + violet line, Secondary dark + #242424 line, Danger tinted); tabs/segmented trays, fields (hairline, accent line on focus), check boxes, cards, badges and status pills (faint tint + tinted hairline), wells; `hero()` is now a plain card; `monogram(mark, size)` is violet letters on a dark tile (no gradient args).
- `shell.rs`: flat backdrop, sidebar with a right hairline, nav items 36 px with the accent only on the open page's icon, a hairline above the stack summary, job bar and notices as bordered surfaces.
- Pages: dashboard (hover, config result tint), versions (active row raised instead of gradient), sites (monograms, badges, PHP panel, delete confirm, password card).
- README's desktop-app paragraph; the user's memory note on the GUI style.

### Verified

- `cargo fmt --check`, `cargo clippy --workspace --all-targets -D warnings` (Windows), `cargo test --workspace`: all green.
- Real window (release build, read-only against the live stack, UI Automation + `PrintWindow`): Dashboard, Logs, Versions, Sites and the New site form at 1920×1032, Dashboard at 1150, the form at 800 px.
- Not run: Linux/macOS clippy, WSL tests and benchmarks — only `wsv-gui` (Windows-only) changed; core and CLI are untouched.
- Global `wsv-gui` reinstalled.

### Still to do

- Nothing for the theme. Possible polish if the user asks: the Dashboard summary as a page header with a bottom hairline (as in the mockup) instead of a card.

### Notes

- The design canvas (private to the user): https://claude.ai/code/artifact/498c71a3-b86a-480a-8caf-17cd4cad1d3b
- NSH border API (nsh-core `element/style.rs`): `border_1()`, `border_r_1()`, `border_t_1()`, `border_color(..)`; they work inside `hover`/`focus`/`checked` refinements too.
