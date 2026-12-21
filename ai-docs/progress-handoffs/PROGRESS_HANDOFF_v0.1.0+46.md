# Progress Handoff

## Current Session: Sites create form — rows line up across the columns (done)

Follow-up to `+45`. The user pointed out that the two columns' rows did not line up: the WordPress column opened with a check box where the Site column opened with a field, and the name's note under its field pushed the title down.

### Decisions

- Each column starts with a header line of fixed height (`PANEL_HEADER_HEIGHT` 26 px, a check box's height): "SITE" alone; "WORDPRESS" with the "Run the WordPress installer now" check box at its end.
- Every field below is a label over an input of the same height, so rows align: Site name ↔ Admin user | Admin password, Site title ↔ Admin email. The hosts check sits alone under the title.
- The name's note (hint, "Opens at …", or the validation error in red) moved onto the label's line, right-aligned, one line (`labelled_with_note`), so it no longer adds height.
- The admin user | password pair uses `labelled_with_note` (no 200 px minimum) with `FORM_PAIR_MIN` 150 px, so it stays side by side down to ~1150 px windows and the rows still line up there.
- With the installer off, its note ("WordPress's own setup page opens when you first visit the site.") is on the right column's first row.

### Done

- `crates/wsv-gui/src/pages/sites.rs`: `form_panel(label, extra)`, `labelled_with_note`, `PANEL_HEADER_HEIGHT`.
- Global `wsv-gui` reinstalled (not running, so not relaunched).

### Verified

- fmt check, clippy `-D warnings` (workspace), `cargo test --workspace`: green.
- Real window (temporary preview example, sandbox env, removed afterwards) at 1920×1032 (empty, invalid name, installer off), 1150 and 800 px: rows aligned in two-column layouts; stacks cleanly at 800.

### Still to do

- Nothing.

### Notes

- In two-column forms, align rows across columns: same-height header lines and label+input rows; put notes on the label line rather than under fields.
