# Progress Handoff

## Current Session: DONE (planning: the database client plan; no code changed)

### Decisions

- The database client will be a **separate Rust project**, not part of WSV. The studied clients are a feature reference only; no code is copied.
- `.agents/anaysis/db-client-features/` is meant to be copied into that project: `PLAN.md` (the plan), `MERGED_FEATURES.md` (the backlog) and the reference files.

### Done

- `PLAN.md`: goals, decisions to confirm (recommended: NSH newest, tokio, sqlx 0.9, sqlparser, keyring-core), workspace layout and Driver trait, rules, 13 phases (0 to 12) that together cover all 283 feature IDs exactly once (checked by script), WSV integration, risks.
- `MERGED_FEATURES.md` and `README.md` reworded for a separate project; `WSV:` notes now describe the integration.

### Verified

- Every ID in `MERGED_FEATURES.md` is in exactly one phase of `PLAN.md`. Crate versions in the plan checked on crates.io on 2026-12-03.

### Still to do

- The user copies the folder to the new project and confirms the decisions in `PLAN.md`. Nothing more planned in WSV for the client, except the integration listed there (after its Phase 3).

### Notes

- NSH is at 0.8.0 on crates.io (WSV uses 0.6.1).
