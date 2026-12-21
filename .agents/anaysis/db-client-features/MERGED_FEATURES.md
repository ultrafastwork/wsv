# Merged database client features

Every feature from the six clients in this folder, merged into one list with duplicates removed. **This is the list to build**, in the order [PLAN.md](PLAN.md) gives. The client is its own Rust project; the studied clients are a feature reference only, and no code is copied.

- The per-app files and the matrix in [README.md](README.md) stay as the record of who has what.
- Where apps do the same thing differently, the item describes the fullest version.
- Each item names its sources: **DD** DBDelve, **BK** Beekeeper Studio, **TP** TablePro, **AN** Antares SQL, **DF** Dataflare, **DS** db-studio.
- Paid features in TablePro and Beekeeper Studio are included like the rest. Nothing here is paid in our client.
- **WSV:** notes cover the integration with WSV and Windows specifics (see [PLAN.md, WSV integration](PLAN.md#wsv-integration)). Items with no note carry over as written.
- IDs are stable: add new items at the end of a section, and don't renumber.

Status: `[ ]` not started, `[x]` done. Tick items here as they ship.

## Contents

1. [Database engines](#1-database-engines)
2. [Connections](#2-connections)
3. [Network and sign-in](#3-network-and-sign-in)
4. [Safety and privacy](#4-safety-and-privacy)
5. [Explorer and navigation](#5-explorer-and-navigation)
6. [SQL editor](#6-sql-editor)
7. [Running queries and results](#7-running-queries-and-results)
8. [Query plans and performance](#8-query-plans-and-performance)
9. [Data grid](#9-data-grid)
10. [Value viewers and formats](#10-value-viewers-and-formats)
11. [Editing data](#11-editing-data)
12. [Test data](#12-test-data)
13. [Table structure](#13-table-structure)
14. [Views, routines, triggers, events and types](#14-views-routines-triggers-events-and-types)
15. [Diagrams](#15-diagrams)
16. [Server administration](#16-server-administration)
17. [Users and privileges](#17-users-and-privileges)
18. [Import](#18-import)
19. [Export and copy](#19-export-and-copy)
20. [Backup, restore, copy and sync](#20-backup-restore-copy-and-sync)
21. [Redis, Valkey and other key-value stores](#21-redis-valkey-and-other-key-value-stores)
22. [Document stores](#22-document-stores)
23. [Dashboards and charts](#23-dashboards-and-charts)
24. [AI](#24-ai)
25. [Automation and integrations](#25-automation-and-integrations)
26. [Sync, sharing and teams](#26-sync-sharing-and-teams)
27. [App shell](#27-app-shell)

---

## 1. Database engines

WSV: start with the engines WSV runs (MySQL, MariaDB, Redis, Valkey) and SQLite; add the rest behind one driver interface (see PLAN.md).

- [ ] **ENG-01** MySQL. *DD BK TP AN DF DS*
- [ ] **ENG-02** MariaDB. *DD BK TP AN DF DS*
- [ ] **ENG-03** Redis, and Valkey, KeyDB, Dragonfly through the same protocol. *DD BK TP DF DS*
- [ ] **ENG-04** SQLite, opened from a file, created if missing; also SQLCipher (encrypted SQLite). *DD BK TP AN DF DS*
- [ ] **ENG-05** PostgreSQL, with forks and wire-compatible servers: CockroachDB, Redshift, GreengageDB, PGlite, KingbaseES. *DD BK TP AN DF DS*
- [ ] **ENG-06** MySQL-protocol servers: TiDB, OceanBase, StarRocks, Databend, Manticore Search. *BK TP DF DS*
- [ ] **ENG-07** SQL Server and Azure SQL. *DD BK TP AN DF DS*
- [ ] **ENG-08** Oracle, without the Instant Client (thin driver). *BK TP DS* (DD through ODBC)
- [ ] **ENG-09** Firebird. *BK AN* (DD through ODBC)
- [ ] **ENG-10** MongoDB, including Atlas SRV. *DD BK TP DS*
- [ ] **ENG-11** ClickHouse over HTTP or TLS, and chDB (embedded). *DD BK TP DF DS*
- [ ] **ENG-12** DuckDB: files, in memory, MotherDuck, remote server. *DD BK TP DF DS*
- [ ] **ENG-13** Turso and libSQL: remote, self-hosted `sqld`, local files. *DD BK TP DF DS*
- [ ] **ENG-14** Cloudflare: D1, R2 SQL/Basin SQL, Workers KV, Workers Analytics Engine. *TP DF DS*
- [ ] **ENG-15** Remote SQLite on a server, live over SSH or as a read-only copy, or through an EchoLite server. *TP DF*
- [ ] **ENG-16** Rqlite. *DF*
- [ ] **ENG-17** Cloud warehouses: Snowflake, BigQuery, Databricks, Trino, Presto. *DD BK TP DF*
- [ ] **ENG-18** Wide-column and cloud stores: Cassandra, ScyllaDB, DynamoDB, Bigtable, Spanner, Firestore, Firebase Realtime Database. *BK TP*
- [ ] **ENG-19** Other engines: SQL Anywhere, SAP HANA, Teradata, Dameng DM8, QuestDB, InfluxDB, SurrealDB, Neo4j, Elasticsearch, Typesense, Qdrant, Weaviate, etcd, Memcached, Kafka, Beancount. *BK TP DF*
- [ ] **ENG-20** Object storage as a key browser: Amazon S3, Cloudflare R2. *DF*
- [ ] **ENG-21** ODBC bridge for any database with an ODBC driver, run as a separate process. *DD*
- [ ] **ENG-22** Driver plugins installed on first use, updated apart from the app. *TP DD*
- [ ] **ENG-23** Drivers loaded on demand to keep the app small. *DF TP*

## 2. Connections

- [ ] **CON-01** Saved connections: create, edit, duplicate, delete. *all*
- [ ] **CON-02** Connection form per engine, with a type picker and the fields each driver adds. *all*
- [ ] **CON-03** Connect from a pasted URL, or open a URL without saving it; copy a connection's URL. *DD BK TP AN DF DS*
- [ ] **CON-04** Test a connection before saving, showing the server version; cancel while connecting. *DD BK TP AN DF*
- [ ] **CON-05** Folders, groups, tags and projects for connections; show one project at a time. *DD BK TP AN*
- [ ] **CON-06** Color, icon (including custom SVG) and label per connection; color can paint the title bar. *DD BK TP AN DS*
- [ ] **CON-07** Environment label (production, staging) that sets safer defaults. *TP*
- [ ] **CON-08** Pin connections; sort by last use; recent list; search all connections. *AN BK TP DF*
- [ ] **CON-09** Home screen listing every connection; disconnect back to it. *DD*
- [ ] **CON-10** Several connections open at once, in one sidebar and one tab strip, or in several windows. *DD BK TP AN DF DS*
- [ ] **CON-11** Strip to switch between open connections and databases; switch from the palette. *TP DD*
- [ ] **CON-12** Switch database and schema on an open connection; per-tab database picker. *all*
- [ ] **CON-13** Limit the databases a connection lists, by name or glob. *DD*
- [ ] **CON-14** Import connections from DBeaver, TablePlus, Sequel Ace, DataGrip, Beekeeper Studio, Navicat and AWS. *DD TP*
- [ ] **CON-15** Read connection settings from a project: `.env` (`DATABASE_URL`), framework config files, DDEV. *DS TP*
- [ ] **CON-16** Export and import connections as a file, optionally encrypted with a password and including passwords. *TP AN DF BK*
- [ ] **CON-17** Share one connection as a link (never with its password). *TP*
- [ ] **CON-18** Credential profiles: one username and password shared by many connections. *TP*
- [ ] **CON-19** Passwords from outside: environment variables, `.env` files, files, shell commands, 1Password and other secret managers, refreshed at each login for short-lived tokens. *DD TP DF*
- [ ] **CON-20** Environment variables inside connection fields. *TP*
- [ ] **CON-21** Ask for credentials at connect time instead of saving them. *AN*
- [ ] **CON-22** SQL run on connect, and connection scripts. *TP DF*
- [ ] **CON-23** Driver settings per engine from a closed list; PostgreSQL service files and `.pgpass`. *DD TP*
- [ ] **CON-24** Health checks, keep-alive, automatic reconnect after a drop, manual reconnect. *BK TP AN DF*
- [ ] **CON-25** Query timeout per connection and globally. *TP*
- [ ] **CON-26** Connection info panel: server version, size, settings. *TP DF AN*
- [ ] **CON-27** Demo database to try the app. *BK TP DF*
- [ ] **CON-28** Open a database file by double-clicking it or dropping it on the window. *BK DF DD*
- [ ] **CON-29** One-connection mode for MySQL (no pool). *AN*

WSV: CON-15 should also offer every WSV site as a ready connection, with the site's own database user.

## 3. Network and sign-in

- [ ] **NET-01** TLS modes from disable to verify-full; CA, client certificate and key, ciphers; allow invalid certificates with a warning. *DD BK TP AN DF*
- [ ] **NET-02** SSH tunnels: password or key, key passphrase, SSH agent, hardware keys, `~/.ssh/config` (aliases, ProxyJump, `Match`), jump hosts, keep-alive, host key checks. *DD BK TP AN DF*
- [ ] **NET-03** SSH tunnel shared by every tab of a connection. *AN*
- [ ] **NET-04** Reusable SSH profiles. *TP*
- [ ] **NET-05** Unix sockets, locally and on the SSH host (optionally as another user). *DD BK TP*
- [ ] **NET-06** SOCKS5 proxy with remote DNS. *TP*
- [ ] **NET-07** Tunnel command: any program that opens a local port (kubectl port-forward and others). *TP*
- [ ] **NET-08** AWS SSM, Cloudflare Tunnel and Cloud SQL Auth Proxy, managed by the app. *DD TP*
- [ ] **NET-09** Cloud sign-in: AWS IAM, Google Cloud IAM, Azure SSO and Entra ID, Azure and AWS CLI credentials. *BK TP AN*
- [ ] **NET-10** Kerberos and Windows (NTLM) sign-in. *BK TP AN*
- [ ] **NET-11** Other engine sign-ins: CockroachDB JWT, Snowflake key pair, SSO and OAuth, service accounts. *BK TP*

## 4. Safety and privacy

- [ ] **SAF-01** Access level per connection: read-only, read-write, full. *DD BK TP AN DF DS*
- [ ] **SAF-02** Read-only enforced by the database session where the engine allows it, not only in the UI. *DS DD*
- [ ] **SAF-03** Confirmation levels for writes and reads, up to an OS sign-in. *TP DD*
- [ ] **SAF-04** Warning on destructive statements at every level: `DROP`, `TRUNCATE`, `DELETE` without `WHERE`, structure changes that lose data. *TP DD*
- [ ] **SAF-05** Statements the app cannot parse ask before running. *DD*
- [ ] **SAF-06** Generated SQL is parsed back and checked before it runs. *DD*
- [ ] **SAF-07** Data masking by column name or type, in the grid, copies, exports, AI and MCP. *TP*
- [ ] **SAF-08** Privacy mode that hides hosts, ports and databases while sharing the screen. *BK*
- [ ] **SAF-09** PIN lock; disconnect on suspend, lock or idle. *BK*
- [ ] **SAF-10** Passwords and passphrases in the system keychain. *DD TP DF*
- [ ] **SAF-11** Execution log of what ran and where. *TP*
- [ ] **SAF-12** Managed settings enforced by an administrator file. *BK TP*
- [ ] **SAF-13** Server-side network access off by default; password and allowed hosts when on. *DS*
- [ ] **SAF-14** No telemetry, or opt-in; diagnostic log kept locally. *DD BK*
- [ ] **SAF-15** SQLite extensions off unless allowed. *BK*

WSV: SAF-03's OS sign-in is Windows Hello. SAF-10 uses the Credential Manager store WSV already has.

## 5. Explorer and navigation

- [ ] **EXP-01** Tree of databases, schemas and objects. *all*
- [ ] **EXP-02** Object kinds: tables, partitioned tables, views, materialized views, foreign tables, dictionaries, sequences, functions, procedures, trigger functions, triggers, events, user-defined types, extensions. *DD BK TP AN DF DS*
- [ ] **EXP-03** Filter the tree; filter schemas; set the active schema. *all*
- [ ] **EXP-04** Hide databases and schemas. *BK TP DD*
- [ ] **EXP-05** Folders and pins for objects, per connection; favorites and recent tables. *DD BK TP*
- [ ] **EXP-06** Sort by name or date added; collapse/expand all; remember folds. *DD*
- [ ] **EXP-07** Table sizes, row counts (estimates on large tables) and comments in the tree. *DD BK TP AN DS*
- [ ] **EXP-08** Sidebar follows the active tab; density setting; show host. *DD*
- [ ] **EXP-09** Context menu: copy name, DDL, `DROP` or `TRUNCATE` statement. *DD AN DF*
- [ ] **EXP-10** Create, rename and drop databases and schemas. *BK TP AN DF*
- [ ] **EXP-11** Create, rename, duplicate, empty (truncate) and drop tables; drop/truncate staged and previewed; several at once; cascade and skip foreign key checks. *BK TP AN DF DS*
- [ ] **EXP-12** Table maintenance: analyze, optimize, vacuum, check, repair. *TP*
- [ ] **EXP-13** Temporary tables listed. *TP*
- [ ] **EXP-14** Refresh the schema over the open session. *DD AN*
- [ ] **EXP-15** Command palette with scopes: commands, objects, saved queries, history, connections. *DD BK TP DF DS*
- [ ] **EXP-16** Open Quickly across every open connection, fuzzy. *TP*
- [ ] **EXP-17** Search the whole database for a value and open the matching rows. *TP*
- [ ] **EXP-18** Back and forward through navigation, per tab. *TP*

## 6. SQL editor

- [ ] **EDT-01** Highlighting per dialect. *all*
- [ ] **EDT-02** Completion of keywords, schemas, tables, columns after `alias.`, functions per dialect, types, casts, enum values; subqueries and CTEs. *all*
- [ ] **EDT-03** Completion inserts table aliases and join conditions from foreign keys; schema-qualified names as an option. *DD TP*
- [ ] **EDT-04** Keyword case and identifier quoting settings. *BK TP*
- [ ] **EDT-05** Snippets. *TP AN*
- [ ] **EDT-06** Formatter with presets (built in and saved); minify. *all*; presets *BK TP*; minify *DF*
- [ ] **EDT-07** Toggle comment, find and replace, code folding, inline diagnostics, invisible characters, word wrap. *DD TP AN*
- [ ] **EDT-08** Multiple cursors. *TP*
- [ ] **EDT-09** Vim mode (with vimrc) and Emacs mode. *BK TP*
- [ ] **EDT-10** Font, size and zoom for the editor. *DD BK TP AN DF*
- [ ] **EDT-11** Query parameters (`:name`, `$1`, `?`) filled in a panel, run as prepared statements, kept with the tab. *BK TP*
- [ ] **EDT-12** Open `.sql` files as tabs; save back; encodings; changes on disk detected; earlier versions. *DD BK TP AN*
- [ ] **EDT-13** Unsaved-file reminder; editor contents saved continuously. *AN DF*
- [ ] **EDT-14** Saved queries in folders, with names, favorites, keywords, versions; import `.sql` files into them. *DD BK TP AN DF DS*
- [ ] **EDT-15** Linked folder of `.sql` files with Git status, commit, pull and push. *TP*
- [ ] **EDT-16** Scratchpad of notes and to-dos with Markdown and tags. *AN*
- [ ] **EDT-17** Query edit history with diff and merge. *BK*
- [ ] **EDT-18** Split editor panes. *TP AN*
- [ ] **EDT-19** Visual join builder from foreign keys. *TP*
- [ ] **EDT-20** Mongo shell statements and redis-cli commands in the editor, parsed without running JavaScript. *DD TP DS*

## 7. Running queries and results

- [ ] **RUN-01** Run all, the selection, or the statement under the cursor (highlighted). *DD BK TP AN DF*
- [ ] **RUN-02** Correct statement splitting per dialect: strings, comments, dollar quotes, `DELIMITER`, `GO`. *DD TP AN*
- [ ] **RUN-03** Cancel a running query on the server. *DD BK TP AN DF*
- [ ] **RUN-04** Several result sets per run, with naming, pinning and next/previous; messages and server output. *DD BK TP AN DF*
- [ ] **RUN-05** Compare two results. *TP*
- [ ] **RUN-06** Result row limit, never by rewriting the statement; fetch all on request. *DD BK TP AN*
- [ ] **RUN-07** Run results straight to a file. *BK*
- [ ] **RUN-08** Duration, affected rows and row count per statement. *DD TP AN DF*
- [ ] **RUN-09** Transactions: detect them and hold a session per tab; manual commit mode with begin, commit, rollback; open transaction bar; idle timeout with auto-rollback warning. *DD BK TP AN DF*
- [ ] **RUN-10** History of every run with time, duration, rows and errors; search, filter, sort, delete, clear. *all*
- [ ] **RUN-11** Query Insights: most run, slowest, got slower, failures. *TP*
- [ ] **RUN-12** Query magics: format result columns by their alias (link, email, check, image, money, progress, stars, Unix time, enum, link to a table). *BK*
- [ ] **RUN-13** Edit query results, joins and aliases included, when the keys are present. *DD BK TP AN*
- [ ] **RUN-14** Notification when a long run finishes. *TP*
- [ ] **RUN-15** Clear error for a result too large, suggesting a `LIMIT`. *DS*

## 8. Query plans and performance

- [ ] **PLN-01** Explain and Explain Analyze. *DD TP*
- [ ] **PLN-02** Plan as diagram, tree or raw text. *DD TP*
- [ ] **PLN-03** Cost badges; row misestimates flagged. *DD TP*
- [ ] **PLN-04** Compare plans; save plans; copy a plan. *DD TP*

## 9. Data grid

- [ ] **GRD-01** Virtualized grid that scrolls millions of rows. *all*
- [ ] **GRD-02** Paging with page size, first/last page, go to page; exact or estimated counts; count on request. *all*
- [ ] **GRD-03** Server-side sort on one or several columns; default sort setting. *all*
- [ ] **GRD-04** Filter bar: column, operator, value; operators per type: `=`, `!=`, `<`, `>`, `<=`, `>=`, contains, starts/ends with, like, ilike, rlike/regex, in list, between, null, empty, and their negations; case matching. *all*
- [ ] **GRD-05** Several conditions joined with all/any; turn single conditions on and off; apply one alone. *DD BK TP AN*
- [ ] **GRD-06** Raw `WHERE` filter. *DD BK TP AN DF*
- [ ] **GRD-07** Filter by cell value, or from the clipboard. *TP AN DF*
- [ ] **GRD-08** Saved filter presets; filters kept per table. *TP*
- [ ] **GRD-09** Value filter on loaded rows, with value counts. *TP*
- [ ] **GRD-10** Find in loaded rows. *TP*
- [ ] **GRD-11** Hide, show, resize, fit, reorder, pin and freeze columns; layout kept per table; reset. *DD BK TP AN DF DS*
- [ ] **GRD-12** Jump to a column. *DD TP*
- [ ] **GRD-13** Wrap text; row height; alternate rows; row numbers. *TP*
- [ ] **GRD-14** Column types in headers. *DD*
- [ ] **GRD-15** Highlight rules for rows and cells; colors by data type. *TP BK*
- [ ] **GRD-16** Selection of cells, ranges, rows and columns; selection sum. *BK TP DF DS*
- [ ] **GRD-17** Row detail panel or sheet with keyboard navigation between rows; edit there. *DD BK TP DF DS*
- [ ] **GRD-18** Follow a foreign key in a new or the same tab; preview the referenced row; expand it inline in the row panel. *DD BK TP AN DF DS*
- [ ] **GRD-19** Reverse foreign keys: find the rows that reference a value. *DD DF*
- [ ] **GRD-20** Large values loaded on demand. *TP*
- [ ] **GRD-21** Auto refresh on an interval. *TP AN*
- [ ] **GRD-22** Live mode: refresh every second and highlight inserted rows and changed cells, pausing while editing. *DS*
- [ ] **GRD-23** Views of a result: grid, JSON, chart, map. *TP*
- [ ] **GRD-24** Numbers right-aligned and shown as stored; number formatting optional. *DD DF*
- [ ] **GRD-25** Copy and paste cell ranges with Excel and Google Sheets, with headers; paste as new rows with a preview. *BK TP DS*
- [ ] **GRD-26** Open a data file (CSV, TSV, JSON, Excel, Parquet) in its own window, as a query; filter, clean up, save. *DD TP*

## 10. Value viewers and formats

- [ ] **VAL-01** JSON viewer and editor with highlighting, folding, line numbers, validation; tree with search. *DD BK TP AN DF DS*
- [ ] **VAL-02** PHP serialized viewer. *TP*
- [ ] **VAL-03** Binary as hex, text or base64, editable; image viewer; load a cell from a file and save it to one. *DD BK TP AN DF*
- [ ] **VAL-04** Decoders: MessagePack, Protobuf, Avro, igbinary, Schema Registry. *TP*
- [ ] **VAL-05** Display formats per column: UUID, Unix time in s/ms, text. *TP DF*
- [ ] **VAL-06** Column transforms by table and column regex. *DF*
- [ ] **VAL-07** Date, time and NULL display settings. *TP*
- [ ] **VAL-08** Geometry and map display. *TP*
- [ ] **VAL-09** Invisible characters marked. *TP*

WSV: VAL-02 also needs PHP serialized **editing** and a serialization-safe search and replace, for WordPress. No app has those.

## 11. Editing data

- [ ] **ROW-01** Edit cells inline, double-click or Enter; editors per type (date/time picker, enum, boolean, foreign key picker, JSON). *all*
- [ ] **ROW-02** Edit long values in a modal editor. *BK AN*
- [ ] **ROW-03** Insert rows with a type-aware form showing defaults and `NOT NULL`. *all*
- [ ] **ROW-04** Duplicate, clone and delete rows, one or many; force delete of dependent rows. *BK TP AN DF DS*
- [ ] **ROW-05** Set NULL, DEFAULT, empty, current time, UUID, SQL function, raw SQL value; fill a column. *DD BK TP AN DF DS*
- [ ] **ROW-06** Staged edits marked by color, applied in one transaction; revert one; discard all; jump between edits. *DD BK TP DS*
- [ ] **ROW-07** Preview the SQL; copy it to the editor. *DD BK TP DF*
- [ ] **ROW-08** Undo and redo. *BK TP DS*
- [ ] **ROW-09** Rows without a primary key: refuse, or name the row by every value and verify it before writing. *BK DD*
- [ ] **ROW-10** Writes guarded against changes made since the read. *DD*
- [ ] **ROW-11** Data Rewind: restore what a save changed. *TP*
- [ ] **ROW-12** Guard against leaving a row with unsaved edits. *DS*

## 12. Test data

- [ ] **GEN-01** Fill a table with generated rows: count, per-column generators (names, addresses, internet, finance, lorem, numbers, dates, UUID, IP and more), language. *TP AN DF*
- [ ] **GEN-02** Fill one cell with a random value or UUID. *AN*

## 13. Table structure

- [ ] **STR-01** Structure view: columns, indexes, constraints, foreign keys, referenced by, triggers, partitions, options. *DD BK TP AN DF DS*
- [ ] **STR-02** DDL view with copy. *DD BK TP AN DF*
- [ ] **STR-03** Create and alter tables visually: name, type, length, unsigned, zero fill, nullable, default, on update, auto-increment, collation, charset, comment, generated columns, column order. *BK TP AN DF DS*
- [ ] **STR-04** Primary keys, composite included. *BK TP AN DS*
- [ ] **STR-05** Indexes: create with ordered columns, unique, method, partial condition, expressions; drop with protection for key indexes. *BK TP AN DF DS*
- [ ] **STR-06** Foreign keys with on delete/update actions. *BK TP AN DF DS*
- [ ] **STR-07** Check constraints. *TP AN DF*
- [ ] **STR-08** Table options: engine, collation, next auto-increment, comment. *TP AN*
- [ ] **STR-09** Changes saved in one `ALTER`, previewed, with warnings for data loss; copy to SQL instead. *BK TP AN*
- [ ] **STR-10** New table from a file. *BK*
- [ ] **STR-11** Schema validation for MongoDB. *BK*

## 14. Views, routines, triggers, events and types

- [ ] **OBJ-01** Create, edit and drop views and materialized views, with algorithm, definer and security options. *TP AN*
- [ ] **OBJ-02** Create, edit, drop and run stored procedures and functions, with parameters, return type, determinism and data access. *AN*
- [ ] **OBJ-03** Create, edit and drop triggers and trigger functions. *AN DF*
- [ ] **OBJ-04** Create, edit and drop MySQL events (schedulers). *AN*
- [ ] **OBJ-05** Read the source of any routine or trigger; open it in an editor. *TP DF*
- [ ] **OBJ-06** User-defined types: enum, composite, domain, range. *TP AN*
- [ ] **OBJ-07** PostgreSQL extensions manager. *TP DF*
- [ ] **OBJ-08** Sequences. *TP DD*
- [ ] **OBJ-09** Routine debugger with breakpoints, steps, call stack and variables. *TP*

## 15. Diagrams

- [ ] **ERD-01** ER diagram of a schema, across schemas, or around one table. *DD BK TP AN DF DS*
- [ ] **ERD-02** Pan, zoom, drag, minimap, search, keys-only view, highlight relations, keyboard navigation. *DD TP AN DF DS*
- [ ] **ERD-03** Export as PNG, SVG or Mermaid; copy as an image. *DD BK TP AN DF*
- [ ] **ERD-04** Edit the schema in the diagram; build a join from it. *TP*

## 16. Server administration

- [ ] **ADM-01** Sessions and processes list with auto refresh; cancel a query; kill a session. *TP AN*
- [ ] **ADM-02** Server metrics and slow queries. *TP*
- [ ] **ADM-03** Server logs with levels, search, live follow and wrap. *DS*
- [ ] **ADM-04** Table health: bloat, unused, redundant and invalid indexes, missing keys, foreign keys without an index, counters near their limit, stale statistics; fixes, tracking, export. *TP*
- [ ] **ADM-05** Live messages: PostgreSQL notifications, Redis channels, Kafka topics. *TP*

WSV: ADM-03 can show the MySQL error and slow logs WSV already writes.

## 17. Users and privileges

- [ ] **USR-01** List users and roles with memberships, status, last login, limits. *DD TP AN*
- [ ] **USR-02** Create, edit and drop users and roles; reset password with a generator; lock/unlock; resource limits. *DD TP AN*
- [ ] **USR-03** Grant and revoke on servers, databases, schemas, tables and columns; effective privileges; staged and reviewed. *DD TP AN*
- [ ] **USR-04** Change your own password without admin rights. *AN*
- [ ] **USR-05** Reports, exported as CSV. *DD*

## 18. Import

- [ ] **IMP-01** Import CSV, TSV, JSON, JSON Lines and Excel into an existing or new table. *DD BK TP DS*
- [ ] **IMP-02** Options: separators detected, header, trim, NULL values, encodings, value rules per column (dates, numbers, booleans). *DD BK TP*
- [ ] **IMP-03** Column mapping, inferred types, preview, every row checked, every statement shown. *DD BK TP*
- [ ] **IMP-04** Update existing rows; several files at once; disable foreign key checks; transaction; stop. *TP AN*
- [ ] **IMP-05** Import from the clipboard. *DD TP*
- [ ] **IMP-06** Import SQL dumps (mysqldump, pg_dump, others) with progress, errors and cancel with rollback. *TP AN*

## 19. Export and copy

- [ ] **OUT-01** Export a result, a filtered table, a whole table or many tables, streamed to the file. *all*
- [ ] **OUT-02** Formats: CSV, TSV, JSON, NDJSON/JSON Lines, SQL `INSERT`, Excel, Markdown, HTML, XML, PHP array, MQL, Parquet, data dictionary. *DD BK TP AN DF DS*
- [ ] **OUT-03** CSV options: delimiter, quotes, line ending, header, decimal separator, encoding, BOM, formula sanitizing. *TP AN*
- [ ] **OUT-04** SQL options: structure, drop, data per object; batch size; max statement size; on conflict; split files; gzip; ZIP; one snapshot; exclude definers and counters; target table name. *TP AN*
- [ ] **OUT-05** Whole schema export: types, sequences, tables, views, routines, triggers, events, privileges in restore order. *DD TP AN*
- [ ] **OUT-06** Per-table filter, row limit and columns; saved selections. *TP*
- [ ] **OUT-07** Copy cells, rows, columns or results as text, CSV, TSV, JSON, Markdown, HTML table, PHP array, `INSERT`; default copy format. *all*
- [ ] **OUT-08** File names with a timestamp; show the file when done. *AN DF*

## 20. Backup, restore, copy and sync

- [ ] **BAK-01** Backup and restore through each engine's tools (`mysqldump`/`mysql`, `pg_dump`/`pg_restore`, `mongodump`, `sqlite3`, `sqlpackage`, DuckDB), or built in. *BK TP DF*
- [ ] **BAK-02** Choose objects, options and custom arguments; review the command; progress, log and cancel. *BK TP DF*
- [ ] **BAK-03** Several databases at once. *TP*
- [ ] **BAK-04** Copy tables and databases to another database, connection or engine. *TP*
- [ ] **BAK-05** Compare two databases' structure and rows; generate and apply a sync script. *TP*

WSV: BAK-01 can use the MySQL tools WSV manages.

## 21. Redis, Valkey and other key-value stores

- [ ] **KV-01** Key browser with type, TTL, size, value preview and memory use; folders by separator. *DD BK TP DF DS*
- [ ] **KV-02** Filter by pattern and type; count. *DD TP DF*
- [ ] **KV-03** Editors for strings, hashes, lists, sets, sorted sets, streams, JSON, time series. *DD BK TP DS*
- [ ] **KV-04** Create, rename, delete keys; set and clear TTL with presets and a live countdown. *DD TP DS*
- [ ] **KV-05** Writes guarded against concurrent changes. *DD*
- [ ] **KV-06** Command console with completion tagged by risk; dangerous commands refused or confirmed. *DD BK TP DF DS*
- [ ] **KV-07** Databases by number; Sentinel and Cluster. *DD TP*
- [ ] **KV-08** Pub/sub viewer. *TP*
- [ ] **KV-09** Backup of a Redis database. *DF*
- [ ] **KV-10** Browsing doesn't change eviction (`NO-TOUCH`). *DD*

## 22. Document stores

- [ ] **DOC-01** Collections as tables with inferred columns; documents as cards with collapsible fields. *DD BK TP DS*
- [ ] **DOC-02** Filters on nested fields and arrays. *TP*
- [ ] **DOC-03** Mongo shell editor and SQL against MongoDB. *DD BK TP*
- [ ] **DOC-04** Indexes, including TTL and sparse. *TP DS*

## 23. Dashboards and charts

- [ ] **DSH-01** Dashboard of widgets backed by SQL: metric, progress, line, bar, area, composed and pie charts; layout; auto refresh. *DF*
- [ ] **DSH-02** Chart a result. *TP DF*

## 24. AI

- [ ] **AI-01** Chat about the connected database. *BK TP DF DS*
- [ ] **AI-02** Tools: schema, columns, samples, run SQL with approval (auto-approval per tool), charts. *BK TP DF*
- [ ] **AI-03** Generate, explain, optimize and fix SQL. *TP DS*
- [ ] **AI-04** Inline suggestions in the editor. *TP*
- [ ] **AI-05** Agent mode with writes held for approval. *TP*
- [ ] **AI-06** Providers with own keys: Anthropic, OpenAI, Gemini, Grok, OpenRouter, Ollama and other OpenAI-compatible endpoints. *BK TP DF DS*
- [ ] **AI-07** AI policy per connection; schema sharing switch; custom instructions. *TP DF DS BK*

## 25. Automation and integrations

- [ ] **AUT-01** MCP server with scoped tokens, connection allowlists and an activity log. *TP*
- [ ] **AUT-02** Calling outside MCP servers. *TP*
- [ ] **AUT-03** Command line: list connections, run queries, export. *TP DF*
- [ ] **AUT-04** URL scheme for opening connections and tables. *TP*
- [ ] **AUT-05** Plugins and a plugin SDK. *BK TP DD*

WSV: AUT-03 is the client's own CLI, with `--json` like `wsv`.

## 26. Sync, sharing and teams

- [ ] **SYN-01** Sync connections, queries and settings between machines, end-to-end encrypted. *BK TP*
- [ ] **SYN-02** Shared links to a query or result, with masked columns. *TP*
- [ ] **SYN-03** Team workspaces and libraries with per-item permissions. *BK TP*
- [ ] **SYN-04** Self-hosted sync server. *TP*

## 27. App shell

- [ ] **APP-01** Tabs: preview tabs, pin, rename, reorder, close others/left/right/all, reopen closed, switch by number, move to a window. *all*
- [ ] **APP-02** Session restored on launch, last results included. *DD BK TP AN*
- [ ] **APP-03** Split tab groups. *TP AN*
- [ ] **APP-04** Show or hide the results pane, sidebar and side panels. *DD BK TP*
- [ ] **APP-05** Every action reachable by keyboard; every shortcut rebindable; shortcuts from other apps. *DD BK TP AN DF*
- [ ] **APP-06** Themes: light, dark, system, glass; built-in and community themes; import from VS Code or Zed; theme editor; interface text size. *DD BK TP AN DF DS*
- [ ] **APP-07** Fonts and sizes for the interface, editor and grid; zoom. *DD TP AN DF*
- [ ] **APP-08** Settings with search. *DD TP*
- [ ] **APP-09** Interface languages, including right-to-left. *TP AN DF*
- [ ] **APP-10** Screen readers and keyboard focus; reduced motion. *AN*
- [ ] **APP-11** Debug console; diagnostic log with copy and verbose mode. *DD AN*
- [ ] **APP-12** Updates with a beta channel. *DD BK TP AN DF DS*
- [ ] **APP-13** Several windows or instances. *BK TP AN DF*
- [ ] **APP-14** Notifications for finished long work. *TP*

WSV: APP-06 can start from WSV's ink theme for a shared look.
