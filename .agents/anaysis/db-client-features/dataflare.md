# Dataflare: feature list

| | |
| --- | --- |
| Repository | <https://github.com/DataflareApp/dataflare> |
| Read at | commit `f33c62e` (2026-10-31); latest version v3.2.6 (2026-10-31) |
| Built with | Rust core, Tauri, TypeScript/React |
| Platforms | Windows x64/ARM64 (portable too), macOS, Linux |
| License | AGPL-3.0 source; the released app's free version is limited to 2 connections, one-time license for more |
| Sources | README, changelog, English interface strings, source tree, CLI source |

## Databases

- SQL: MySQL, MariaDB, PostgreSQL, CockroachDB, SQLite, SQLCipher, SQL Server, ClickHouse, chDB, DuckDB, BigQuery, Databend, Databricks, Manticore Search, PGlite (experimental), Presto, Trino, QuestDB, Rqlite, Turso/libSQL, Cloudflare D1, Basin SQL, Workers Analytics Engine
- Remote SQLite through EchoLite
- Key-value (added as experimental): Redis, Cloudflare Workers KV, Amazon S3, Cloudflare R2
- Some drivers are loaded dynamically to keep the app small

## Connections

- Saved connections with search, duplicate, import/export (unencrypted JSON), import from URL, copy URL
- Test, showing the server version; connect in a new window; reconnect; switch by keyboard
- Several windows; open database files from the file manager
- TLS certificates and modes; SSH proxy with SSH agent
- Initial SQL on connect; PostgreSQL extension schema
- Password scripts: from environment variables, `.env` files, files, shell commands, 1Password CLI
- Read-only mode (a UI limit only, as its own note says)
- Connection info panel
- Built-in Chinook demo database

## Explorer

- Tables and views, saved queries; quick search (fuzzy command search)
- Create databases and schemas; rename and drop schemas; duplicate tables
- Managers for functions, triggers and PostgreSQL extensions

## SQL editor

- Highlighting, completion, combination keywords, per-engine functions and types
- Saves in real time; run selection, current statement or all; stop
- Format and minify; query history; duration
- Manual commit mode

## Data grid

- Filter (builder and raw `WHERE`, column search, quick filter from the clipboard), sort, page, page size
- Multi-row selection; select all; fit or minimize columns
- Edit cell or row, insert, duplicate and delete rows; set NULL, DEFAULT, empty, raw SQL value, current time
- Load cell from a text or binary file; view JSON
- SQL preview before running
- Foreign key navigation in both directions
- Column transform rules by table/column regex; Unix times as ISO 8601; bytes format; number format
- Copy as CSV, JSON, SQL; export table (page or all rows) to CSV, JSON, SQL

## Data generation

- Random rows: choices, text, boolean, integer, float, UUID, email, date, time, Unix time, IP, custom value

## Schema

- Create and edit table: columns, defaults, checks, foreign keys, indexes
- Schema manager: diagram of tables and relations, search, image export and copy, copy DDL

## Dashboard

- Widgets from SQL queries: metric, progress, line, bar, area, composed and pie charts; auto refresh; layout

## Backup

- SQLite, DuckDB, MySQL, PostgreSQL and Redis, with options and logs

## Key-value

- Key browser with namespaces, search, value preview; console

## AI

- Chat with tools: schema, column samples, run SQL, generate charts; approval or auto-approval per tool
- Several providers and custom base URLs; custom instructions; chat list and Markdown

## App

- CLI: list connections, run a query
- Languages: English, German, French, Simplified Chinese, Japanese, Thai
- Light/dark, fonts, zoom, word wrap; keyboard shortcuts page
- Tabs: recently used order, close others/all
- Update check
