# Beekeeper Studio: feature list

| | |
| --- | --- |
| Repository | <https://github.com/beekeeper-studio/beekeeper-studio> |
| Read at | commit `ec4c91e` (2026-11-30); latest stable v6.3.4 (2026-11-30) |
| Built with | TypeScript, Vue, Electron |
| Platforms | Windows x64/ARM64, macOS, Linux |
| License | GPLv3 for the community code; paid features are in the same repository under a commercial license |
| Sources | README, `docs/`, default config file, menus and component list, release notes |

**(paid)** marks features that the repository's edition table, or the feature's own page, limits to paid editions.

## Databases

- Community: PostgreSQL, MySQL, MariaDB, SQLite, SQL Server, Amazon Redshift, CockroachDB, TiDB, Google BigQuery, Redis, GreengageDB
- **(paid)** Oracle, Cassandra, ScyllaDB, Firebird, LibSQL, ClickHouse, DuckDB, SQL Anywhere, MongoDB, Trino/Presto, SurrealDB, Snowflake; DynamoDB (beta)
- Coming: SAP HANA

## Connections

- Form or pasted database URL; TCP or Unix socket
- Saved connections with folders, colors and a recent list
- Import connections from files; open a SQLite file by double-clicking it
- Bundled demo database
- TLS with trusted, supplied or verified certificates
- SSH tunnels that read `~/.ssh/config`, including `Match` blocks
- Read-only mode
- Amazon IAM **(paid)**, Azure web SSO **(paid)**, Azure and AWS CLI credentials **(paid)**, CockroachDB JWT
- Kerberos for MongoDB **(paid, enterprise)**
- Reconnect and lost-connection handling; several windows
- Switch or create a database from the sidebar

## Security and privacy

- Privacy mode hides hosts, ports and databases while sharing the screen
- PIN lock; disconnect on suspend, lock or idle
- Administrator config file enforced over user settings
- Works offline, including license validation; telemetry opt-in
- SQLite runtime extensions off unless enabled

## Explorer

- Tables, views, materialized views, routines, grouped by schema
- Filter, pin, hide entities and schemas; quick search over everything
- Rename, duplicate, truncate and drop entities
- Tables, saved queries and history tabs; secondary JSON sidebar

## SQL editor

- Highlighting and completion of tables, columns and keywords, with configurable keyword case and identifier quoting
- Run everything, the current query (highlighted) or the selection
- Run straight to a file **(paid)**
- Query parameters (`:name`, `$1`, `?`), configurable per database
- Automatic transaction detection; manual transaction mode with begin, commit, rollback, idle timeout and auto-rollback warning
- Formatter with built-in and saved presets
- Saved queries in folders; import `.sql` files; run history; query edit history with diff and merge
- Vim keymap with a vimrc
- Multiple result sets, result row limit, cancel
- Visualize button and editor extensions through plugins

## Query magics

Format result columns by naming them: link, email, check mark, image, money, progress bar, stars, Unix time, custom enum, link to another table.

## Data grid

- Spreadsheet-like selection of ranges; copy/paste with Excel and Google Sheets; paste as new rows
- Filter builder (equality, comparison, like, in, null) and raw SQL; multiple filters
- Sort, page, jump to first/last page; hide and resize columns; colors by data type
- Foreign key navigation
- Staged edits with green/red/orange marks, applied in one transaction; reset; copy the changes to SQL
- Editing needs a primary key (SQLite `rowid` counts)
- Add, clone and delete rows; set ranges to NULL; undo/redo
- Modal editor for JSON and long values; date/time picker; binary as hex or base64
- Edit query results, joins included **(paid)**
- JSON sidebar with inline foreign key expansion and regex search **(paid)**

## Schema

- Visual create and alter table: columns, auto-increment, primary keys, indexes, relations
- Triggers and partitions listed; MongoDB schema validation
- Copy generated SQL instead of applying it
- ER diagram across schemas, exported or copied as an image **(paid)**

## Import, export, backup

- Export a table, filtered view or query result; whole results streamed to a file
- Formats: CSV, SQL inserts, JSON, JSON Lines for tables; CSV, Excel, JSON, Markdown, TSV for query results
- Copy rows as TSV, JSON, Markdown or `INSERT`
- Multi-table export **(paid)**
- Import CSV, JSON, JSON Lines and Excel into an existing or new table, with separator detection, NULL values, preview, column mapping and inferred types **(paid)**
- Backup and restore through `pg_dump`/`pg_restore`, `mysqldump`/`mysql`, `sqlite3`: choose entities, options and custom arguments, review the command, watch progress **(paid)**

## AI

- AI Shell: chat that explores the schema and runs SQL with permission, custom instructions, own API key **(paid)**

## Collaboration

- Cloud workspaces for connections and queries **(paid)**
- Team folders, per-item view/edit permissions, roles **(paid)**

## Redis and MongoDB

- Redis: browse, view and edit keys, command shell, ReJSON, SSH and TLS
- MongoDB **(paid)**: grid, REPL, SQL against MongoDB, schema editing, import/export, backup

## App

- Plugin system with a manager, auto-update and community plugins; plugin SDK
- Themes (Default, Solarized, Dracula, GitHub, community themes) in light, dark or auto
- Configurable keybindings and behavior in INI files
- Tabs: reopen closed, switch by number, confirm unsaved; minimal mode; zoom
- Stable and beta update channels
