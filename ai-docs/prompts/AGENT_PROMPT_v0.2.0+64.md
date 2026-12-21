# Agent Prompt

## Instructions for Next AI Agent

> [!IMPORTANT]
> Read `AGENTS.md` first. It contains the global project rules and conventions.

> [!IMPORTANT]
> Always use PowerShell 7 (`pwsh`), never Windows PowerShell (`powershell.exe`), both in code and in commands.

## The task: design review of the WSV desktop app against WordPress Studio, then redesign proposals

(The user's task, summarized. This session ran it; see `PROGRESS_HANDOFF_v0.2.0+64.md` for the result.)

Research and design only: no edits to app source files.

1. **Screenshots** into `ai-docs/design-review/studio/` and `ai-docs/design-review/wsv/`. Studio through computer use on its window only, stopping before anything that changes a site, an account or a setting. WSV with `PrintWindow` only (never the screen), at 1920×1032 maximized and a narrower width: every sidebar page, the tray menu, dialogs, running/stopped, job/progress and error states.
2. **Analysis** in `ai-docs/design-review/ANALYSIS.md`, citing the screenshot files: IA, layout, visual language, status/feedback, workflows with click counts, empty/first-run/error states. End with **Keep from WSV**, **Adopt from Studio**, **Drop or fix**. Check every recommendation against NSH 0.10.1 (look APIs up in the crate source) and the ink theme (call out any break).
3. **Proposals:** 2–3 distinct directions as Claude artifacts (static, high-fidelity HTML at 1920×1032, the main page plus at least one other page), each with its layout idea, what it takes from Studio, what it keeps from WSV, and its NSH risk. Then ask the user in a chat dialog which direction to take or mix.
4. **Redesign prompt** in `AGENT_PROMPT.md` after the choice: the direction with links to its artifact and screenshots, a page-by-page spec (layout, components, states, spacing tokens), the files to change in `crates/wsv-gui/`, the order of work in small steps that keep the app working, testing (headless `tests/app.rs`, UI Automation ids, `PrintWindow` at wide and narrow widths against the mockup), the permissions note, the quality gates, and reinstalling `wsv-gui` at the end. Then the handoff process (update, archive, renew), commit and push.

Permissions (the user's words): "Ask me in a chat confirmation dialog. Say exactly what to approve or do, and why. Then wait for my answer." Don't skip the step, don't switch to a lesser method, and don't leave it as a "manual step" in a footnote. Don't approve permission prompts yourself or try to get around them. After the user confirms, check that it worked, then continue on your own.
