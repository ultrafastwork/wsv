# TablePro: feature list

| | |
| --- | --- |
| Repository | <https://github.com/TableProApp/TablePro> |
| Read at | tree `7926fa6` (2026-12-03); latest stable macOS release v0.88.0 (2026-11-24) |
| Built with | macOS/iOS: Swift. Linux: Rust + GTK 4. Windows: C# + WinUI 3. Linux and Windows share a Rust core |
| Platforms | macOS and iOS/iPadOS stable, Linux public beta, **Windows in development (no release)** |
| License | AGPL-3.0-or-later; paid Pro and Team plans for some features |
| Sources | README, the Linux README and the full documentation at <https://docs.tablepro.app> |

The list describes the **macOS** app unless it says otherwise. It is the most complete one. **(Pro)** and **(Team)** mark paid features.

## Databases

- macOS: 47 engines. Built in: PostgreSQL, MySQL, MariaDB, SQLite, Redis, ClickHouse, Redshift, CockroachDB, PGlite, TiDB, OceanBase, Databend. Through signed plugins: SQL Server, MongoDB, Oracle, DuckDB, Cassandra/ScyllaDB, DynamoDB, BigQuery, Bigtable, Spanner, Snowflake, Elasticsearch, etcd, Kafka, Memcached, Neo4j, InfluxDB, Firestore, Qdrant, Weaviate, Typesense, SurrealDB, Trino/Presto, SAP HANA, Teradata, libSQL/Turso, Cloudflare D1/R2 SQL, StarRocks, Dameng, KingbaseES, Beancount and others
- Linux: 11 engines. iPhone/iPad: 13

## Connections

- Form with panes, pasted URL, or open a URL without saving it; test connection
- Groups, tags, colors, icons, favorites, environment (production and others), projects
- Switching strip for all open connections and databases; several windows; recent list
- Import from TablePlus, Sequel Ace, DBeaver, DataGrip, Beekeeper Studio, Navicat, and from AWS
- Create a connection from a project folder's config files; DDEV integration
- Export to a file (encrypted with credentials: **Pro**), share links, linked folders **(Pro)**, Team Catalog **(Team)**
- Credential profiles shared between connections; passwords from secret managers or commands; environment variables in fields **(Pro)**
- Startup commands and connection scripts; health checks and reconnect; query timeout

## Network and sign-in

- TLS modes with certificates; client certificates
- SSH tunnels: agents, 2FA, jump hosts, `~/.ssh/config`, Unix sockets, reusable profiles
- Cloudflare Tunnel, Cloud SQL Auth Proxy, SOCKS5 proxy, or any tunnel command (kubectl, AWS SSM)
- AWS IAM, Google Cloud IAM, Kerberos and cloud sign-ins per engine
- Remote SQLite files over SSH, live or as a read-only copy

## Safety

- Safe Mode per connection, six levels from silent to read-only, with confirmation and Touch ID
- Dangerous statements warned about at every level
- Data masking rules by column or type, covering grid, copies, exports, AI and MCP
- Execution log; trusted links; managed configuration for organizations

## Explorer

- Tables, views, materialized views, sequences, types, routines, triggers, events, extensions
- Filters, folders, favorites, recent tables, temporary tables, schema filtering, row counts and comments
- Open Quickly: fuzzy search in one or all open connections
- Search database: find a value in any table and column
- Create/rename/drop databases and schemas; drop, truncate (staged), rename, maintenance

## SQL editor

- Highlighting, completion (aliases, CTEs, join conditions, enum values, casts), inline diagnostics, code folding, find/replace, formatter with shareable rules
- Multi-cursor, Vim and Emacs modes
- Run selection, current statement or all; per-tab database picker; stop on the server
- Query parameters with prepared statements
- Transactions: open transaction bar, manual commit
- Split panes, tabs with preview, pin, rename, reopen, move between windows and connections
- Open and save `.sql` files, encodings, external changes, earlier versions
- Saved queries with folders, keywords, fields and versions; linked SQL folders with Git status, commit, pull and push
- History in SQLite with full-text search; Query Insights: most run, slowest, regressions **(Pro)**
- Results: several per run, pinning, naming, compare two results, server output
- Join builder from foreign keys

## Query plans

- EXPLAIN as diagram, tree or raw; cost badges; compare plans; saved plans

## Data grid

- Multi-column sort, value filters, filter bar with presets, match all/any, raw SQL, filter by cell value, nested document fields
- Highlight rules, freeze/hide/reorder/wrap columns, jump to column, find in rows, selection sum, auto refresh
- Foreign keys: follow, preview, pick from a searchable list, back/forward
- Large values loaded on demand; invisible characters shown; value formats (UUID, dates, text)
- Viewers: JSON tree, PHP serialized, hex, image, MessagePack, Protobuf, Avro, igbinary; row inspector
- Views: data, JSON, chart **(Pro)**, map
- Copy as several formats

## Editing

- Staged edits, inserts, deletes, duplicates; preview SQL; undo/redo
- Set NULL, DEFAULT, empty, UUID, SQL functions; fill column; paste rows
- Data Rewind: restore a save **(Pro)**
- Generate test rows

## Schema and server

- Visual structure editor: columns, indexes, foreign keys, checks, options, comments, partitions, triggers, DDL
- Create tables and views; user-defined types
- ER diagram with editing and export
- Routine source browser; step debugger for PL/pgSQL and Oracle PL/SQL
- Users and roles with effective privileges and staged GRANT/REVOKE
- Server dashboard: sessions (cancel/kill), metrics, slow queries, saved queries
- Table Health: bloat, unused/redundant/invalid indexes, missing keys, counters near their limit, stale statistics
- Live messages: PostgreSQL notify, Redis pub/sub, Kafka
- Compare & Sync structure and rows between databases **(Pro)**
- Copy tables and databases across connections and engines

## Import, export, backup

- Export CSV, JSON/NDJSON, SQL (gzip, batch size, split, snapshot), XLSX, MQL, Parquet (plugin), data dictionary; per-table filter, columns, saved selections
- Import SQL, CSV, JSON, XLSX, clipboard: mapping, updates of existing rows, several files
- Data file windows for CSV, TSV, JSON and Excel: filter, clean up, save
- Backup/restore with each engine's tools (`pg_dump`, `mysqldump`, `mongodump`, `sqlite3`, `sqlpackage`, DuckDB)

## Redis

- Standalone, Sentinel and Cluster; ACL users; key folders by separator; type, TTL, length and value; command editor

## AI and automation

- Assistant across 16 providers (Ollama and custom endpoints included): chat with tools, inline suggestions, review, explain, optimize, fix
- Agent mode with approval of writes; per-connection AI policy
- MCP server with scoped tokens and an activity log (48 tools); use of outside MCP servers
- Raycast, terminal command, AppleScript, Shortcuts, URL scheme

## Sync and teams

- iCloud or end-to-end encrypted TablePro Sync **(Pro)**; shared links (limits lifted with **Pro**); Team Library **(Team)**; self-hosted server

## App

- Themes, theme editor, VS Code import; rebindable shortcuts; notifications; several languages; driver plugins

## Windows preview

Documented so far: staged row editing with primary keys, filter bar (rules or raw SQL), structure and DDL view, routine/trigger/sequence source, history, projects, export to CSV, JSON, Excel, Markdown, HTML, XML and `INSERT`, shared links.
