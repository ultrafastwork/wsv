# Database client: plan

A native database client for Windows, written in Rust, with every feature in [MERGED_FEATURES.md](MERGED_FEATURES.md). It is its own project, separate from WSV, and works with any database, with WSV-managed databases as one integration.

The clients we studied are only a feature reference. We build everything ourselves in Rust and copy no code.

## Files to copy into the new project

| File | Role |
| --- | --- |
| `PLAN.md` (this file) | Goals, architecture, phases, rules |
| `MERGED_FEATURES.md` | The backlog: 283 features with stable IDs and `[ ]`/`[x]` status |
| `README.md` and the six per-app files | Reference: which client has what, and how each describes it |

Keep them together in one folder (for example `docs/features/`) so the links work. In `MERGED_FEATURES.md`, the notes marked **WSV:** describe the WSV integration (see [WSV integration](#wsv-integration)), not changes to WSV itself.

## Goals

1. **Fast and light.** Starts in under a second, stays small in memory, scrolls millions of rows smoothly. No Electron, no web view.
2. **Safe with real data.** Nothing writes without a preview or a deliberate choice; read-only really means read-only.
3. **Complete.** Every item in `MERGED_FEATURES.md`, in the order below.
4. **Windows first.** The core stays portable; macOS and Linux follow when the GUI toolkit allows it.
5. **Free.** No paid tier; features that are paid in other clients are free here.

## Decisions to confirm before starting

Each has a recommendation; change it before Phase 0 if you disagree.

| Decision | Recommendation | Why |
| --- | --- | --- |
| GUI toolkit | **NSH**, newest version (0.8.0 on 2026-12-03) | You know it from WSV; it is native Win32/Direct2D and has a virtual `DataTable`, a code `Editor`, `Tree`, `Command`, `SplitView`, dock and diff views. Alternatives: GPUI 0.2 (Zed's; DBDelve uses it), Slint 1.19, egui 0.38, iced 0.14 |
| Async runtime | **tokio** in the core | Most drivers (sqlx, tiberius, mongodb, clickhouse) are async; NSH already runs tokio |
| MySQL, PostgreSQL, SQLite drivers | **sqlx 0.9** | One crate, three engines, maintained; drop to `mysql_async`/`tokio-postgres`/`rusqlite` per engine only where sqlx lacks something (for example text protocol or cancel) |
| SQL parsing | **sqlparser 0.64** for classifying and splitting, plus our own splitter for engine quirks (`DELIMITER`, `GO`, dollar quotes) | Safety checks need to know what a statement does |
| Highlighting | The GUI editor's own highlighter, or tree-sitter 0.27 if it lacks SQL dialects | |
| Secrets | **keyring-core 1.1** with the Windows Credential Manager store | Same as WSV |
| App data | One SQLite file (connections without secrets, history, saved queries, settings) through rusqlite or sqlx | Searchable history, atomic writes |
| Name | Open | |

## Architecture

A Cargo workspace:

```text
crates/
  dbc-core/      # no GUI: connection store, settings, secrets, history, safety checks,
                 #   SQL splitting/classifying, import/export, the Driver trait
  dbc-drivers/   # one module (or crate) per engine, each implementing Driver
  dbc-gui/       # the desktop app: calls only dbc-core
  dbc-cli/       # command line: list connections, run queries, export (--json)
```

(`dbc` is a placeholder name.)

**The Driver trait** is the most important design. Every engine answers the same questions, and the GUI never sees an engine type:

- Connect, test, disconnect, reconnect; server version and info.
- Catalog: databases, schemas, objects by kind, columns, keys, indexes, constraints, triggers, routines, DDL.
- Run a statement with a row limit and a cancel token, streaming rows as rendered values plus column metadata.
- Write: the statements an edit, insert or delete becomes, and whether the target can be edited at all.
- Capabilities: what the engine supports (schemas, transactions, explain, users, backup tool...), so the GUI hides what doesn't apply.
- Dialect: quoting, operators, types, functions and keywords for completion.

Values cross the trait as one enum (null, text, number kept exact as text, bytes, date/time, JSON...), never as driver types.

**Threads.** The GUI thread never waits on a database. Every call runs on the runtime and reports back; long work (export, import, backup) is a job with progress and cancel.

**Safety layer** in `dbc-core`, used by the GUI, CLI, AI and MCP alike: classify each statement (read, write, DDL, destructive), check it against the connection's access level, and parse generated SQL back before running it.

## Rules

- Quality gates for every change: `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test`, and a real run against live databases.
- Integration tests against real servers in Docker (MySQL, MariaDB, PostgreSQL, Redis/Valkey, SQL Server...), one suite per driver, all run in CI.
- GUI tests headless with a fake core; real-window checks through UI Automation.
- Benchmarks from Phase 1 on: start time, idle memory, time to show 1,000 rows, scrolling 1M rows. Publish them.
- Secrets never in logs, command lines or error text; passwords to external tools through environment or temp option files.
- Newest crate versions, majors included; check each crate had a release in the last ~6 months.
- No telemetry. The diagnostic log stays on the machine.
- Tick `[x]` in `MERGED_FEATURES.md` as each item ships.

## Phases

Each phase ends with a release that someone can use. The IDs refer to `MERGED_FEATURES.md`; together the phases cover every ID.

### Phase 0: Foundation

The workspace, the empty app window, and the plumbing every later phase needs.

- Workspace and CI, the Driver trait, the value type, the app-data database, settings, logging.
- Connection store and form, test, secrets in the keychain.
- IDs: CON-01, CON-02, CON-04, SAF-10, SAF-14, APP-11

Done when: you can save a connection, test it, and find its password only in the Credential Manager.

### Phase 1: Browse MySQL, MariaDB and SQLite

Read-only browsing that already beats the alternatives on speed.

- IDs: ENG-01, ENG-02, ENG-04, CON-03, CON-10, CON-12, CON-28, SAF-01, SAF-02, EXP-01, EXP-02, EXP-03, EXP-07, EXP-14, GRD-01, GRD-02, GRD-03, GRD-04, GRD-05, GRD-06, GRD-11, GRD-12, GRD-13, GRD-14, GRD-24, VAL-01, VAL-03, VAL-07, VAL-09, STR-01, STR-02, OUT-07, APP-04

Done when: a 1M-row table opens, sorts, filters and scrolls smoothly, and the benchmarks are recorded.

### Phase 2: SQL editor and running queries

- IDs: EDT-01, EDT-02, EDT-04, EDT-06, EDT-07, EDT-10, EDT-12, EDT-13, EDT-14, RUN-01, RUN-02, RUN-03, RUN-04, RUN-06, RUN-08, RUN-09, RUN-10, RUN-15, EXP-15, APP-01, APP-02, APP-05

Done when: a mixed script with `DELIMITER` blocks runs statement by statement, can be cancelled, and lands in searchable history.

### Phase 3: Editing data safely

- IDs: ROW-01, ROW-02, ROW-03, ROW-04, ROW-05, ROW-06, ROW-07, ROW-08, ROW-09, ROW-10, ROW-12, RUN-13, SAF-03, SAF-04, SAF-05, SAF-06, GRD-16, GRD-17, GRD-18, GRD-19, GRD-25, VAL-02, EXP-18
- Plus the two WordPress items noted under VAL-02: editing PHP serialized values, and a serialization-safe search and replace.

Done when: every write is previewed, staged edits apply in one transaction, and a row changed by someone else since it was read is refused.

### Phase 4: Structure, objects and diagrams

- IDs: STR-03, STR-04, STR-05, STR-06, STR-07, STR-08, STR-09, OBJ-01, OBJ-02, OBJ-03, OBJ-04, OBJ-05, OBJ-08, EXP-09, EXP-10, EXP-11, EXP-12, EXP-13, ERD-01, ERD-02, ERD-03, ERD-04

### Phase 5: Import, export, backup and test data

- IDs: IMP-01, IMP-02, IMP-03, IMP-04, IMP-05, IMP-06, OUT-01, OUT-02, OUT-03, OUT-04, OUT-05, OUT-06, OUT-08, BAK-01, BAK-02, BAK-03, GEN-01, GEN-02, STR-10

### Phase 6: Redis and Valkey

- IDs: ENG-03, KV-01, KV-02, KV-03, KV-04, KV-05, KV-06, KV-07, KV-08, KV-09, KV-10, EDT-20

### Phase 7: Connections, network and privacy in depth

- IDs: CON-05, CON-06, CON-07, CON-08, CON-09, CON-11, CON-13, CON-14, CON-15, CON-16, CON-17, CON-18, CON-19, CON-20, CON-21, CON-22, CON-23, CON-24, CON-25, CON-26, CON-27, CON-29, NET-01, NET-02, NET-03, NET-04, NET-05, NET-06, NET-07, NET-08, NET-09, NET-10, NET-11, SAF-07, SAF-08, SAF-09, SAF-11, SAF-12, SAF-13, SAF-15, EXP-04, EXP-05, EXP-06, EXP-08

### Phase 8: Server administration, users and performance

- IDs: ADM-01, ADM-02, ADM-03, ADM-04, ADM-05, USR-01, USR-02, USR-03, USR-04, USR-05, PLN-01, PLN-02, PLN-03, PLN-04, RUN-05, RUN-07, RUN-11, RUN-12, RUN-14

### Phase 9: Power-user editor and grid

- IDs: ROW-11, EDT-03, EDT-05, EDT-08, EDT-09, EDT-11, EDT-15, EDT-16, EDT-17, EDT-18, EDT-19, GRD-07, GRD-08, GRD-09, GRD-10, GRD-15, GRD-20, GRD-21, GRD-22, GRD-23, GRD-26, VAL-04, VAL-05, VAL-06, VAL-08, EXP-16, EXP-17, APP-03, APP-06, APP-07, APP-08, APP-09, APP-10, APP-12, APP-13, APP-14

### Phase 10: More engines

Each engine is a driver plus its tests; add them in order of demand. PostgreSQL and SQL Server first.

- IDs: ENG-05, ENG-06, ENG-07, ENG-08, ENG-09, ENG-10, ENG-11, ENG-12, ENG-13, ENG-14, ENG-15, ENG-16, ENG-17, ENG-18, ENG-19, ENG-20, ENG-21, ENG-22, ENG-23, DOC-01, DOC-02, DOC-03, DOC-04, OBJ-06, OBJ-07, OBJ-09, STR-11

### Phase 11: AI, automation and dashboards

- IDs: AI-01, AI-02, AI-03, AI-04, AI-05, AI-06, AI-07, AUT-01, AUT-02, AUT-03, AUT-04, AUT-05, DSH-01, DSH-02

AI and MCP go through the same safety layer as the user: access levels, masking and approval.

### Phase 12: Sync, sharing and teams

- IDs: SYN-01, SYN-02, SYN-03, SYN-04, BAK-04, BAK-05

## WSV integration

The client stays independent; WSV only knows how to open it. Planned for after Phase 3:

- **Sites as connections** (CON-15): read WSV's sites (`wsv site list --json`) and offer each site's database as a ready connection, with the site's own database user.
- **Open from WSV**: a URL scheme or command-line argument (AUT-04) so `wsv-gui` can open the client on a site's database or on MySQL as root.
- **Credentials**: read MySQL's root password from WSV's Credential Manager entry only with the user's consent.
- **Logs** (ADM-03): show the MySQL error and slow logs WSV writes.
- **Backups** (BAK-01): use the MySQL tools WSV manages.

## Risks

| Risk | Plan |
| --- | --- |
| The scope (283 items) | Ship by phases; each release is useful alone |
| GUI toolkit limits (large grids, editor, accessibility) | Prototype the grid and the editor with 1M rows in week one of Phase 1 before building on them |
| Driver gaps (cancel, text protocol, exact decimals) | Driver tests on day one; switch crates per engine where needed |
| Writing to the wrong row | Primary keys or full-row verification, staged writes, previews (Phase 3 rules) |
| Engines we can't run locally (cloud warehouses) | Mock servers in tests plus manual checks; mark such drivers beta |
