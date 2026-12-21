# Progress Handoff

## Current Session: Sites create form — polished at 1920×1080 (done)

Follow-up to `+43`/`+44`. The user's screen is **1920×1080 (100% scale)**; they asked me to screenshot it there myself and refine until it looks good.

### Decisions

- Judged at 1920×1032 (maximized), 1150 and 800 px. Problems at 1920 with `+44`: the "What gets created" rows had labels far left and lone dashes ~750 px away on the right, and that panel made the left column much taller than the right.
- **What gets created** is now a full-width strip under both columns: cells (label over value, `SUMMARY_CELL_MIN` 190 px, auto-fit) in one row at 1920, wrapping when narrower. Before a valid name it shows faint templates with `‹name›` (`C:/www/‹name›`, `‹name›_user`, `http://‹name›.local`, …) instead of dashes; "not added" when the hosts box is unticked.
- **Site title** moved to the left (Site) column, under the name, still only while the installer is ticked: the columns are now balanced (left: name, title, hosts; right: installer, admin user | password, email).
- The columns grid uses `items_start()`: stretched to the row's height, the left column's growing fields (`labelled` is `flex_1`) spread apart at ~1150 px.

### Done

- `crates/wsv-gui/src/pages/sites.rs`: `summary_cell` (replaces `summary_row`), `NAME_PLACEHOLDER`, `SUMMARY_CELL_MIN`; layout as above.
- Global `wsv-gui` reinstalled (it was not running, so not relaunched).

### Verified

- fmt check, clippy `-D warnings` (workspace), `cargo test --workspace`: green.
- Real window (temporary example binary with its own app id + `PREVIEW_W`/`PREVIEW_H`, sandbox env; removed afterwards): 1920×1032 empty / typed / installer off, 1150 and 800 px.

### Still to do

- Nothing.

### Notes

- Capture at the user's real size: 1920×1032 for a maximized window on their 1920×1080 screen.
