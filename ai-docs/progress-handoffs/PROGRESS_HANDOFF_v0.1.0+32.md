# Progress Handoff

## Previous Session: Rust rewrite planning (2026-11-21)

### Summary

This was a planning session; no application code changed. With the user, we decided to rewrite WSV in Rust as a Cargo workspace (`wsv-core` + `wsv-cli` + `wsv-gui`). Priorities: reliably managing Nginx, PHP and MySQL (plus more services later), performance, both a CLI and a GUI, cross-platform later. The GUI framework is NSH (FerroUI is the fallback; Whisker is ruled out). The CLI crates are clap, inquire, indicatif, ureq 3, anstream and comfy-table, with no tokio in the CLI.

### Files Modified (Current Session)

- `ai-docs/plans/RUST_REWRITE_PLAN.md` (new): master plan, with decisions, layout, parity checklist, performance budgets and phases 0–8
- `ai-docs/prompts/AGENT_PROMPT.md`: the next agent starts Phase 0/1 of the plan

### Changes Summary

Documentation only. The next session starts Phase 0 (Scaffold) and then Phase 1 (core + `stack status/start/stop/restart`).
