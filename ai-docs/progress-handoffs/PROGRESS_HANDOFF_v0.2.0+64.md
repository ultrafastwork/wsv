# Progress Handoff

## Session: design review vs. WordPress Studio, redesign proposals (v0.2.0)

Research and design only: no app source files changed.

### Decisions (the user's)

- **Direction A, "Control room"** for the redesign: a sidebar of services and sites with status dots, an Overview page, a page per site with a ⋯ menu, toasts in place of notices. Mockup: https://claude.ai/artifact/NGfDo2D9aZsBKo5VZbBLAx (source `ai-docs/design-review/mockups/direction-a.html`).
- The implementation spec is the new `ai-docs/prompts/AGENT_PROMPT.md`.

### Done

- **Screenshots, WSV** (`ai-docs/design-review/wsv/`, 27 PNGs, `PrintWindow` only):
  - every page at 1920×1032 and 1000×800
  - job progress, all running, the Nginx config test, the new-site form (plain, advanced, narrow)
  - Stack pages (PHP, MySQL, Mailpit not installed), stop with no feedback, the tray menu
  - sandbox: six services, the site list, details and PHP panels, an error notice
- **Screenshots, Studio 2.7.1** (`ai-docs/design-review/studio/`, 15 PNGs):
  - the site canvas, an error toast, the site menu, site settings
  - add site (three steps), narrow, the sidebar hidden, a site starting
  - app settings opened from the sidebar gear: General, Appearance, Hosting, Keyboard
- **`ai-docs/design-review/ANALYSIS.md`:**
  - comparisons: IA, layout, visual language, status and feedback, workflows with click counts, empty and error states
  - NSH 0.10.1 APIs verified in the crate source (§7), ink-theme checks (§8)
  - the lists Keep from WSV / Adopt from Studio / Drop or fix
  - bugs noticed, plus the proposals and the decision
- **Three mockups** (`ai-docs/design-review/mockups/`, sharing `ink.css`), created as Claude artifacts:
  - A, Control room: https://claude.ai/artifact/NGfDo2D9aZsBKo5VZbBLAx (frames A1 Overview, A2 site page with menu, A3 Overview at 1000×800)
  - B, Rail and master–detail: https://claude.ai/artifact/JA2cjLRAEdhjFftiQEzEJj
  - C, Sites first: https://claude.ai/artifact/Kt8tCcxqGasDVP9tsUGkR5
- **`AGENT_PROMPT.md`:** the spec for Direction A, with:
  - tokens, page by page, the files, the order of work
  - test ids, testing, permissions, done-when

### Verified

- Each mockup was checked in the browser pane at real size; Direction C's popover was moved under its chip.
- The live stack was left as found (only MySQL running), and so was the sandbox (all services stopped). The test sites `design-blog` and `client-shop` were deleted from the sandbox (database, Nginx config, hosts entry, folder).

### Still to do

- Build Direction A (next session).
- **Studio's "MapSteps" site stayed on "Starting"** for 8+ minutes after a start/stop test that the user approved. It never reached running and was left as is. The user may need to stop it in Studio.
- `wsv site create … --https` hung in the sandbox (ANALYSIS.md, "Bugs noticed"): not investigated.
- MySQL 8.4.13.1 and 9.7 LTS are still not in the catalog.

### Notes

- No builds this session. `D:\cargo-target\debug` exists from a cargo process this session didn't start, so it was left alone.
- Free space at the end: C: 15.9 GB, D: 61.2 GB.
- Studio only repaints while visible: `PrintWindow` of a covered Studio window is stale. Its native ⋮ menu can't be captured that way.
