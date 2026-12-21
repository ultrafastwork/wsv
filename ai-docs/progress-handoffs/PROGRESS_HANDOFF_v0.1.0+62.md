# Progress Handoff

## Current Session: the new wsv logo (done)

The user replaced the wsv logo with a new one: a green folded-ribbon "W" (`D:\Downloads\wsv-logo.png`, 2048×2048 on an opaque gray background; the Windows Downloads folder is `D:\Downloads`). The old purple/teal/blue "WSV" logo is gone from the repo.

### Decisions

- The new logo replaces the old files in place (same names), so nothing that refers to them changed: `assets/wsv-logo.png` (README), `assets/wsv-mark.png` (GUI sidebar), `assets/wsv.ico` (both executables, through `assets/resources.rs`).
- The gray background was cut out by "greenness" (G above max(R, B): 0 at ≤ 16, opaque at ≥ 36, smoothstep between), the edges un-mixed from the sampled background colour, specks under 5000 px dropped, and everything more than ~4 px inside the outline made opaque (the deep green folds came out partly see-through otherwise). Then cropped to the W with 6 px of margin.

### Done

- `assets/wsv-logo.png`: 1729×1051, transparent (was 962×512).
- `assets/wsv-mark.png`: 178×108 (was 203×108).
- The sidebar brand (`crates/wsv-gui/src/shell.rs`, `brand()`): at full width (36 pt tall) the W looked too big, so at the user's request it is now a compact logo: the W, 22 pt wide, in a 34 pt tile (`RAISED` fill, `BORDER_STRONG` hairline, 8 pt radius, like the service tiles), beside "wsv" (sm, semibold) over "Web stack for Windows" (xs, muted). `AGENTS.md` layout note updated.
- `assets/wsv.ico`: the W centred on a transparent square, 16, 20, 24, 32, 40, 48, 64, 128 and 256 px.
- Global `wsv` and `wsv-gui` reinstalled with the new icon.

### Verified

- fmt, clippy `-D warnings` (Windows), `cargo test --workspace`, `cargo build --release`.
- Composited on the GUI's near-black and on white: clean edges, no gray halo, no specks.
- Real window (release `wsv-gui`, maximized 1936×1168 incl. frame, `PrintWindow`): the sidebar shows the boxed green W beside "wsv" / "Web stack for Windows", above MENU.

### Still to do

- The GUI accent is still violet (`ui/theme.rs`, chosen to go with the old purple logo). The user may want it green to match the new logo: ask before changing it.

### Notes

- The global Python's numpy and Pillow are built for 3.14 while scoop's Python is 3.15, so neither imports. Image work ran with `uv run --no-project --python 3.13 --with pillow python -I <script>`; the script lived in the session scratchpad.
- Disk: `cargo clean --profile dev` freed 19.7 GiB; scratch removed. Free afterwards: C: 14.9 GB, D: 65.6 GB.
