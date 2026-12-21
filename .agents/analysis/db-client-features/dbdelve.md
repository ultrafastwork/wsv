# DBDelve: feature list

| | |
| --- | --- |
| Repository | <https://github.com/ShayanAbbas1/dbdelve> |
| Read at | commit `ba99825` (2026-12-02); latest stable v0.8.0 (2026-11-25) |
| Built with | Rust, GPUI (native, no Electron or JVM) |
| Platforms | Windows x86_64, macOS (Apple silicon), Linux x86_64/aarch64 |
| License | GPL-3.0; no paid tier |
| Sources | README, `docs/`, release notes, and the source (actions, keybindings, settings, modules) |

Items marked **(nightly)** were merged after v0.8.0. They come from nightly release notes.

## Databases

- Built in: PostgreSQL, MySQL, MariaDB, SQLite, Turso, DuckDB, Snowflake, SQL Server, MongoDB, Redis (also Valkey, KeyDB, Dragonfly), ClickHouse
- Any other database with an ODBC driver, through a bundled bridge that runs as a separate process (Db2, Oracle, SAP HANA, Teradata, Firebird, BigQuery, Trino, Access and others)

## Connections

- Connection form with engine picker, or paste a connection URL; **Test** before saving
- Import every saved connection, with passwords and SSH settings, from DBeaver, or from TablePlus on macOS
- Projects to group connections; home screen listing them all; disconnect back to it
- Work across several connections at once in one sidebar and one tab strip
- Color per connection, which can paint the title bar
- Duplicate and edit connections; connection settings opened from the explorer **(nightly)**
- Switch connection or database from the palette
- PostgreSQL service names (`pg_service.conf`) and `.pgpass`
- Per-engine driver properties from a closed list
- Filter which databases a connection lists, by exact name or `*`/`?` glob **(nightly)**
- MySQL fallback to a host's other addresses

## Security and safety

- Access mode per connection: Read-only, Read-write or Full; asks before destructive statements
- Statements it cannot parse ask first (setting)
- Generated SQL is parsed back and checked before it is allowed to run
- TLS modes including verify-ca and verify-full, with a custom root certificate
- Passwords and key passphrases in the system keychain
- Password command: run a program at login for short-lived tokens (RDS IAM and similar), with optional caching in memory
- SSH tunnels through the system `ssh` (config, agent, ProxyJump, hardware keys, key passphrase)
- PostgreSQL Unix socket over SSH, optionally as another user
- AWS SSM tunnels, with local checks for the AWS CLI and plugin
- No telemetry; the only own request is an update check, which can be turned off

## Explorer

- Tables, partitioned tables, views, materialized views, foreign tables, dictionaries, functions, procedures, sequences
- Fuzzy filter, collapse/expand all schemas, set the active schema
- Folders and pins for objects, per connection; sort by name or date added
- Sidebar follows the active tab; optional sizes and host; compact or comfortable density
- Copy name, DDL, `DROP` or `TRUNCATE` statement
- Files section for `.sql` files
- Refresh the schema over the open session

## SQL editor

- Syntax highlighting, formatter, toggle comment, editor zoom
- Completion of tables, columns after `alias.`, built-in functions per dialect
- Inserts an alias with each table, and join conditions implied by foreign keys; optional schema-qualified names
- Run the statement under the cursor or all of them; cancel on the server
- Correct statement splitting per dialect (strings, comments, dollar quotes, MySQL escapes)
- Multiple results per run with next/previous, plus a messages view
- Row limit per query tab, or none, without rewriting the statement
- Manual commit: toggle auto-commit, commit, rollback
- Saved queries; query history with time, duration, rows and errors, filter and sort
- Open `.sql` files; query tabs backed by files and saved back
- Session restored on launch, last results included
- MongoDB editor for mongosh-style statements (parsed, no JavaScript executed)
- Redis editor for redis-cli commands, with completion that tags commands read, write, script or destructive

## Query plans

- Explain and Explain Analyze shown as a highlighted tree in its own pane
- Row misestimates flagged; copy the plan

## Data grid

- Virtualized; scrolls a million rows
- Server-side sort, paging, row limit (custom or none)
- Filter bars joined with AND/OR: equals, not equals, contains, not contains, starts/ends with, greater, less, null, empty, in list, between, regex; plus raw SQL
- Hide, pin and size columns, layout kept across restarts; go to column; optional column types in headers **(nightly)**
- Row panel: one row in full, highlighted JSON, editing of long values
- Follow a foreign key, and find the rows that reference a key
- Copy a cell, row, selection or results as text, CSV, CSV with header, JSON, `INSERT` or table formats; copy only picked cells and columns **(nightly)**
- Binary columns parsed and edited as hex, text or base64
- Numbers right-aligned and shown as stored

## Editing rows

- Cell edits become statements shown for review before they run
- Edit modes per view, including draft rows with a verified apply
- Insert form; set NULL, empty or default; delete row, or the selected rows **(nightly)**
- Apply or discard all edits; jump between edits
- Rows without a unique key are named by every value and proven before writing, where the engine allows
- Edit rows read through an ODBC driver

## Structure and diagrams

- Structure grid: columns, indexes, constraints, foreign keys, referenced by
- ER diagram of a schema: layered layout, pan, zoom, drag, search, keyboard navigation, keys-only view, neighbourhood of one table
- Export the diagram as SVG, PNG or Mermaid
- No visual create/alter table designer was found

## Users and roles

- Users and Roles tab **(nightly)**: users, roles, memberships, last login, limits
- PostgreSQL: create/edit users and roles, reset password, deactivate/reactivate, show and edit grants
- MySQL and MariaDB: read-only view of accounts, roles and grants
- Reports, exported as CSV

## Import and export

- Import rows from CSV, TSV or JSON files, or the clipboard: column mapping, per-column value rules, every row checked, every statement shown
- Export results or a whole table as CSV, TSV, JSON or SQL; fetch every row of a capped result on request
- Export a schema's tables and rows as one SQL file
- Drop a CSV, Excel, Parquet or JSON file on the window to query it in an in-memory DuckDB

## Redis specifics

- Keys grid with type, TTL and value preview; filter by key pattern and type
- Open a key as a bounded, editable result (string, hash, list, set, sorted set; streams, JSON and time series read-only)
- Edit values, TTL and names with collision and concurrent-change checks
- Cancel through `CLIENT KILL`; browsing does not affect eviction (`NO-TOUCH`)

## App

- Command palette with scopes: commands, objects, saved queries, history, connections
- Every shortcut rebindable; every action reachable from the keyboard
- Tabs: drag to reorder, close all, preview limits; hide the results pane
- Themes in dark, light and glass; match the system; live preview; import from Zed and VS Code; own theme files reloaded on change
- Separate font and size for chrome, editor and grid
- One-click updates on Windows, macOS and Linux; nightly channel installed side by side
- Local diagnostic log with **Copy Diagnostics**, verbose mode
