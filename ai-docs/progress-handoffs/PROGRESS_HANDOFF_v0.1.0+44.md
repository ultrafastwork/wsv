# Progress Handoff

## Current Session: Sites create form — use the window's width (done)

Follow-up to `PROGRESS_HANDOFF_v0.1.0+43.md`. On the user's wide window (~1650 px) the +43 form, capped at 760 px, filled only the left half of a full-width card. It was checked only at 1280 px; check the GUI at the user's width too (~1700 px) as well as narrow.

### Decisions

- No fixed cap. The form body is a grid of columns at least 340 px wide (`FORM_PANEL_MIN`, `repeat(auto-fit, minmax(..))`, 40 px column gap): two columns from ~1000 px wide windows up, stacked below.
- Left column **Site**: name (+ live note), the hosts check, and a **What gets created** well: folder (document root + name), database, database user (`site::db_names`), address (`site::url`) and hosts entry (`127.0.0.1 <host>` or "not added"); a dash until the name is valid.
- Right column **WordPress**: installer check; title; admin user | password (a pair grid, min 200 px, stacks when narrow); email.
- `create_form` now takes the page's `loaded` signal (for the document root).

### Done

- `crates/wsv-gui/src/pages/sites.rs`: helpers `columns`, `form_panel`, `summary_row`; `form_grid` and `FORM_MAX_WIDTH` removed.
- Global `wsv-gui` reinstalled (it was not running, so not relaunched).

### Verified

- fmt check, clippy `-D warnings` (workspace), `cargo test --workspace` (11 headless UI tests): green.
- Real window (temporary example binary with its own app id, sandbox env; removed afterwards): captured at 1700, 1150 and 800 px wide.

### Still to do

- Nothing.

### Notes

- The user wants autonomous work carried through to the end (reinstall included) when they say so; see the memory `work-autonomously`.
