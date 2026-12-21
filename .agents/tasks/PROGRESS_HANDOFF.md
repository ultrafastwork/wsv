# Progress Handoff

## Current Session: DONE (background update checks and an update notification in the tray; released as v0.3.1)

Earlier sessions: `git log -p -- .agents/tasks/PROGRESS_HANDOFF.md`.

### Decisions

- **The app checks for updates while it runs, not just at launch.** `wsv-gui` lives in the tray for weeks, and before this change a release was found only on a restart or **Check now**. Now there's an hourly NSH timer (`model::UPDATE_TICK`, in `lib.rs`): it checks every tick while the window is on screen and every 6th tick (`UPDATE_TICKS_HIDDEN`) while the app is tray-only (`model::update_check_due`). It's an NSH timer and not `Instant` arithmetic, so the headless test can fast-forward it.
- **Background checks are quiet** (`Store::check_update_quietly` → `ask_for_update`). They don't show "Checking…", only one request runs at a time, and a failure keeps what was already known, so a check while offline neither hides an offer nor shows "Couldn't check". A failure still shows when "Checking…" is on screen (the launch check and Check now). Check now during a background check shows "Checking…", and that check's result then lands.
- **Notify, never install by itself** (matches "nothing installs by itself"):
  - The tray menu gets **Update to vX…** (at the top, with a separator), and the tooltip gets the line "Update to vX available".
  - A Windows toast "wsv X is available" (NSH `show_notification`, id `update`) shows once per version, and only while the window is off screen (on screen, the sidebar's link says it). Clicking it, or the menu entry, opens Settings (`tray::announce`).
- Toasts use NSH's own support: `run_app` sets the AppUserModelID, and the first notification writes `HKCU\Software\Classes\AppUserModelId\dev.wsv.gui` plus the CLSID used for clicks. `wsv-gui.exe --nsh-unregister` removes them. wsv has no uninstaller yet, so nothing calls that.

### Done

- `model.rs`: `UPDATE_TICK`, `UPDATE_TICKS_HIDDEN`, `update_check_due`; `tray_tooltip(services, update)`.
- `store.rs`: `check_update` (shows Checking), `check_update_quietly`, the shared `ask_for_update` with the `update_asking` guard; `in_root` is `pub(crate)` so the tray runs its tasks under the root.
- `lib.rs`: the hourly update timer.
- `tray.rs`: the menu entry, the tooltip line, `announce` (the toast + the listener for clicks on it).
- `tests/app.rs`: `Fake.newer` is now a `Mutex` (+ `offline`, `checks`), `start_with(fake, clock)`. New test `a_release_published_later_is_found_in_the_background`: on a manual clock it finds a release an hour later, an offline background check keeps the offer, and Check now reports the failure. `model.rs` tests the timing rule and the tooltip.
- README › Updates describes the cadence, the tray and the notification.

### Verified

- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`: clean. `cargo test --workspace`: 8 + 159 + 19 + 39 passed. CLI and core are unchanged, so no Linux/macOS clippy or benchmarks were needed.
- Real app: I built a temporary copy that claimed to be version 0.2.9 under the app id `dev.wsv.gui.verify`, so it could run next to the user's installed instance, and ran it with `--hidden` in the sandbox env.
  - Windows' notification store (`wpndatabase.db`, read from a copy) has its toast "wsv 0.3.0 is available".
  - A second launch opened the window with "Update to v0.3.0 →" in the sidebar (`.agents/screenshots/update-sidebar.png`, local).
  - Afterwards: `--nsh-unregister` removed the test registration, the patch was reverted, and `release/wsv-gui.exe` was rebuilt from the real code. The user's installed wsv-gui was not touched.
- Not checked in the real window: the tray menu entry and the tooltip (the notification area is outside the wsv window, and only the wsv window may be imaged), and clicking the toast. The code paths are small; the menu entry and the toast click both call the same `open_updates`.

### Still to do

- Released as **v0.3.1** (`pwsh scripts/release.ps1 -Notes …`, user-facing notes). The GitHub release is Latest with the zip (10.1 MB), `latest.json` and `.sig`; the feed (`releases/latest/download/latest.json`) reports 0.3.1. The user's installed 0.3.0 checks only at launch or on Check now (0.3.0 has no background checks), so it finds 0.3.1 at its next start or on **Check now**.
- Optional (from the earlier discussion): download in the background so Install only swaps and restarts; "Skip this version"; `wsv self-update` for CLI-only users (would move the updater out of wsv-gui only, so it's the user's call).
- MySQL 8.4.13.1 and the 9.7 LTS line are still not in the catalog; the tray's optional site list (ask first).

### Notes

- Headless tests can drive timers with `EngineConfig.clock = Clock::manual(..)` and `Headless::fast_forward`; `std::time::Instant` doesn't follow that clock.
- A copy started from the agent's shell shows toasts (they're the system's), but its window stays hidden; start it from the terminal panel to see the window.
- Disk cleanup: `cargo clean --profile dev` freed 11.3 GiB; scratch files were removed. Free space after: C: 16.1 GB, D: 63.1 GB.
