# Database client features

Features of six database clients, collected on 2026-12-03 for our own database client, a separate Rust project.

**[PLAN.md](PLAN.md) is the plan, and [MERGED_FEATURES.md](MERGED_FEATURES.md) the list to build:** every feature of the six, merged into one checklist without duplicates, with stable IDs and WSV notes. The files and tables below stay as the record of which app has what.

## Index

| File | App | Built with | Windows | License | Release read |
| --- | --- | --- | --- | --- | --- |
| [dbdelve.md](dbdelve.md) | DBDelve | Rust, GPUI | Yes | GPL-3.0 | v0.8.0 and nightlies |
| [beekeeper-studio.md](beekeeper-studio.md) | Beekeeper Studio | Electron, Vue | Yes | GPLv3 + commercial | v6.3.4 |
| [tablepro.md](tablepro.md) | TablePro | Swift (macOS), Rust + GTK (Linux), WinUI 3 (Windows) | In development | AGPL-3.0 | v0.88.0 (macOS) |
| [antares.md](antares.md) | Antares SQL | Electron, Vue | Yes | MIT | v0.7.35 and 0.7.36 betas |
| [dataflare.md](dataflare.md) | Dataflare | Rust, Tauri, React | Yes | AGPL-3.0 | v3.2.6 |
| [db-studio.md](db-studio.md) | db-studio | Node, React, Electron | Yes | Apache-2.0 | v2.2.1 |

## How to read the list

Columns: **DD** DBDelve, **BK** Beekeeper Studio, **TP** TablePro (macOS), **AN** Antares, **DF** Dataflare, **DS** db-studio.

| Mark | Meaning |
| --- | --- |
| ✓ | Has it |
| $ | Has it in a paid plan (TablePro, Beekeeper) |
| β | Only in a beta or nightly build |
| ◐ | Partly; see the app's file |
| (empty) | Not found in the sources read; not proof that it is missing |

- The lists come from documentation, release notes, interface strings and parts of the source. The apps were not run.
- DBDelve and Beekeeper Studio were read from full clones. The others were read through GitHub's API and their websites.
- Dataflare's free version is limited to 2 connections; its features are not split by plan.

## 1. Databases

| Feature | DD | BK | TP | AN | DF | DS |
| --- | :-: | :-: | :-: | :-: | :-: | :-: |
| MySQL | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |
| MariaDB | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |
| PostgreSQL | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |
| SQLite | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |
| Redis | ✓ | ✓ | ✓ | | ✓ | ✓ |
| Valkey named as supported | ✓ | | | | | ✓ |
| SQL Server | ✓ | ✓ | ✓ | β | ✓ | ✓ |
| Oracle | ◐ | $ | ✓ | | | ✓ |
| MongoDB | ✓ | $ | ✓ | | | ✓ |
| ClickHouse | ✓ | $ | ✓ | | ✓ | ✓ |
| DuckDB | ✓ | $ | ✓ | | ✓ | ✓ |
| Turso / libSQL | ✓ | $ | ✓ | | ✓ | ✓ |
| Cloudflare D1 | | | ✓ | | ✓ | ✓ |
| CockroachDB | | ✓ | ✓ | | ✓ | ✓ |
| TiDB | | ✓ | ✓ | | | ✓ |
| Firebird | ◐ | $ | | ✓ | | |
| Snowflake | ✓ | $ | ✓ | | | |
| BigQuery | ◐ | ✓ | ✓ | | ✓ | |
| Cassandra / ScyllaDB | | $ | ✓ | | | |
| Trino / Presto | ◐ | $ | ✓ | | ✓ | |
| Object storage or cloud key-value | | | | | ✓ | |
| Search, vector, graph or queue engines | | | ✓ | | ◐ | |
| ODBC bridge for anything else | ✓ | | | | | |
| Driver plugins | ◐ | | ✓ | | | |

## 2. Connections

| Feature | DD | BK | TP | AN | DF | DS |
| --- | :-: | :-: | :-: | :-: | :-: | :-: |
| Saved connections | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |
| Connect from a URL | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |
| Test connection | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |
| Read settings from `.env` or a project folder | | | ✓ | | ◐ | ✓ |
| Folders, groups or projects | ✓ | ✓ | ✓ | ✓ | | |
| Colors | ✓ | ✓ | ✓ | ✓ | | ✓ |
| Several connections open at once | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |
| Switch database | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |
| Import from other clients | ✓ | | ✓ | | | |
| Export and import connections | | ◐ | ✓ | ✓ | ✓ | |
| Encrypted connection export | | | $ | ✓ | | |
| Passwords from commands, files or secret managers | ✓ | | ✓ | | ✓ | |
| Startup SQL | | | ✓ | | ✓ | |
| Automatic reconnect or health check | ◐ | ✓ | ✓ | β | ◐ | |
| Demo database | | ✓ | ◐ | | ✓ | |
| Connection or server info panel | | | ✓ | ✓ | ✓ | ✓ |

## 3. Network, sign-in and safety

| Feature | DD | BK | TP | AN | DF | DS |
| --- | :-: | :-: | :-: | :-: | :-: | :-: |
| TLS options and certificates | ✓ | ✓ | ✓ | ✓ | ✓ | |
| SSH tunnel | ✓ | ✓ | ✓ | ✓ | ✓ | |
| Uses `~/.ssh/config` | ✓ | ✓ | ✓ | | | |
| AWS SSM, Cloudflare or other tunnels | ✓ | | ✓ | | | |
| Cloud IAM or SSO sign-in | ◐ | $ | ✓ | β | | |
| Secrets in the system keychain | ✓ | | ✓ | | ◐ | |
| Read-only connections | ✓ | ✓ | ✓ | ✓ | ◐ | ✓ |
| Confirmation levels for writes | ✓ | | ✓ | | | |
| Preview of SQL before edits run | ✓ | ✓ | ✓ | | ✓ | ◐ |
| Warning on destructive statements | ✓ | | ✓ | ◐ | | |
| Data masking | | | ✓ | | | |
| Privacy mode for screen sharing | | ✓ | ◐ | | | |
| PIN lock or idle disconnect | | ✓ | | | | |
| No telemetry, or opt-in | ✓ | ✓ | | | | |

## 4. Explorer and search

| Feature | DD | BK | TP | AN | DF | DS |
| --- | :-: | :-: | :-: | :-: | :-: | :-: |
| Tables and views tree with filter | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |
| Functions and procedures listed | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |
| Triggers listed | | ◐ | ✓ | ✓ | ✓ | |
| MySQL events | | | ✓ | ✓ | | |
| Sequences | ✓ | | ✓ | | | |
| User-defined types | | | ✓ | β | | |
| Pins, favorites or folders for objects | ✓ | ✓ | ✓ | | | |
| Hide schemas or databases | β | ✓ | ✓ | | | ◐ |
| Table sizes or row counts | ✓ | ✓ | ✓ | ✓ | | ✓ |
| Command palette or quick search | ✓ | ✓ | ✓ | | ✓ | ✓ |
| Search a value in the whole database | | | ✓ | | | |
| Create or drop a database | | ✓ | ✓ | ✓ | ✓ | |
| Drop and truncate tables | ✓ | ✓ | ✓ | ✓ | ✓ | ◐ |
| Rename tables | | ✓ | ✓ | ✓ | ◐ | ✓ |
| Duplicate tables | | ✓ | ✓ | ✓ | ✓ | |

## 5. SQL editor

| Feature | DD | BK | TP | AN | DF | DS |
| --- | :-: | :-: | :-: | :-: | :-: | :-: |
| Highlighting | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |
| Schema-aware completion | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |
| Join conditions from foreign keys | ✓ | | ✓ | | | |
| Formatter | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |
| Format presets | | ✓ | ✓ | | | |
| Run selection or current statement | ✓ | ✓ | ✓ | ✓ | ✓ | |
| Multiple result sets | ✓ | ✓ | ✓ | ✓ | ✓ | |
| Cancel a running query | ✓ | ✓ | ✓ | ✓ | ✓ | |
| Result row limit | ✓ | ✓ | ✓ | β | | |
| Manual commit and rollback | ✓ | ✓ | ✓ | ✓ | ✓ | |
| Query parameters | | ✓ | ✓ | ◐ | | |
| Saved queries | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |
| Query history | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |
| Query statistics and regressions | | | $ | | | |
| Open and save `.sql` files | ✓ | ◐ | ✓ | ✓ | | |
| Multi-cursor | | | ✓ | | | |
| Vim mode | | ✓ | ✓ | | | |
| Code folding, inline diagnostics | | | ✓ | | | |
| Snippets | | | ✓ | β | | |
| Notes or to-dos | | | | ✓ | | |
| Compare or pin results | | | ✓ | | | |
| Explain plan viewer | ✓ | | ✓ | | | |
| Visual join builder | | | ✓ | | | |

## 6. Data grid

| Feature | DD | BK | TP | AN | DF | DS |
| --- | :-: | :-: | :-: | :-: | :-: | :-: |
| Virtualized grid, paging, server-side sort | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |
| Filter builder | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |
| Raw `WHERE` filter | ✓ | ✓ | ✓ | β | ✓ | |
| Filter by cell value | | | ✓ | β | ◐ | |
| Hide columns | ✓ | ✓ | ✓ | β | | ✓ |
| Pin or freeze columns | ✓ | | ✓ | | | |
| Reorder columns | | | ✓ | | | ✓ |
| Column layout remembered | ✓ | | ✓ | β | | ✓ |
| Follow foreign keys | ✓ | ✓ | ✓ | β | ✓ | ✓ |
| Reverse foreign keys | ✓ | | | | ✓ | |
| Foreign key picker | | | ✓ | ✓ | | ✓ |
| Row detail panel | ✓ | $ | ✓ | | ✓ | ✓ |
| JSON viewer or editor | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |
| PHP serialized viewer | | | ✓ | | | |
| Binary view (hex, image) | ✓ | ◐ | ✓ | ✓ | ✓ | |
| Display formats or transforms | | ✓ | ✓ | | ✓ | |
| Highlight rules | | | ✓ | | | |
| Auto refresh or live mode | | | ✓ | ✓ | | ✓ |
| Changed cells highlighted live | | | | | | ✓ |
| Copy as several formats | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |
| Copy and paste with spreadsheets | | ✓ | ✓ | ◐ | | ✓ |
| Charts or maps from results | | ◐ | $ | | ✓ | |
| Open data files (CSV, Excel, Parquet, JSON) | ✓ | | ✓ | | | |

## 7. Editing rows

| Feature | DD | BK | TP | AN | DF | DS |
| --- | :-: | :-: | :-: | :-: | :-: | :-: |
| Edit cells, insert and delete rows | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |
| Staged edits, applied together | ✓ | ✓ | ✓ | | | ✓ |
| Undo edits | ◐ | ✓ | ✓ | | | ✓ |
| Duplicate rows | | ✓ | ✓ | ✓ | ✓ | ✓ |
| Set NULL | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |
| Set empty or default | ✓ | | ✓ | | ✓ | ✓ |
| Edit query results | ✓ | $ | ✓ | ✓ | | |
| Restore an earlier save | | | $ | | | |
| Generate test data | | | ✓ | ✓ | ✓ | |

## 8. Schema design

| Feature | DD | BK | TP | AN | DF | DS |
| --- | :-: | :-: | :-: | :-: | :-: | :-: |
| View structure and DDL | ✓ | ✓ | ✓ | ✓ | ✓ | ◐ |
| Create and alter tables visually | | ✓ | ✓ | ✓ | ✓ | ✓ |
| Manage indexes | | ✓ | ✓ | ✓ | ✓ | ✓ |
| Manage foreign keys | | ✓ | ✓ | ✓ | ✓ | ✓ |
| Check constraints | | | ✓ | ✓ | ✓ | |
| Create or edit views | | ◐ | ✓ | ✓ | | |
| Edit routines and triggers | | | ◐ | ✓ | ◐ | |
| ER diagram | ✓ | $ | ✓ | β | ✓ | ✓ |
| Export the diagram | ✓ | $ | ✓ | β | ✓ | |
| Edit schema in the diagram | | | ✓ | | | |
| Compare and sync databases | | | $ | | | |

## 9. Server administration

| Feature | DD | BK | TP | AN | DF | DS |
| --- | :-: | :-: | :-: | :-: | :-: | :-: |
| Process or session list, kill | | | ✓ | ✓ | | |
| Server metrics, slow queries | | | ✓ | | | |
| Server logs | | | | | | ✓ |
| Users and privileges | β | | ✓ | β | | |
| Table health and maintenance | | | ✓ | | | |
| Routine debugger | | | ✓ | | | |
| Dashboards from queries | | | ◐ | | ✓ | |

## 10. Import, export and backup

| Feature | DD | BK | TP | AN | DF | DS |
| --- | :-: | :-: | :-: | :-: | :-: | :-: |
| Export CSV and JSON | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |
| Export SQL inserts | ✓ | ✓ | ✓ | ✓ | ✓ | |
| Export Excel | | ✓ | ✓ | | | ✓ |
| Export Markdown | | ✓ | | β | | |
| Export PHP array | | | | ✓ | | |
| Export a schema or several tables | ✓ | $ | ✓ | ✓ | ✓ | |
| Import CSV or JSON rows | ✓ | $ | ✓ | | | ✓ |
| Import Excel rows | | $ | ✓ | | | ✓ |
| Column mapping | ✓ | $ | ✓ | | | |
| Import a SQL dump | ◐ | ◐ | ✓ | ✓ | | |
| Backup with native tools | | $ | ✓ | | ✓ | |
| Restore with native tools | | $ | ✓ | | | |
| Copy tables across connections | | | ✓ | | | |

## 11. Redis and key-value

| Feature | DD | BK | TP | AN | DF | DS |
| --- | :-: | :-: | :-: | :-: | :-: | :-: |
| Key browser | ✓ | ✓ | ✓ | | ✓ | ✓ |
| Key folders by separator | | | ✓ | | ✓ | |
| TTL view and edit | ✓ | | ✓ | | | ✓ |
| Editors per data type | ✓ | ◐ | ✓ | | | ✓ |
| Memory use per key | | | | | | ✓ |
| Command console | ✓ | ✓ | ✓ | | ✓ | ✓ |
| Pub/sub viewer | | | ✓ | | | |
| Sentinel and Cluster | | | ✓ | | | |
| Backup Redis | | | | | ✓ | |

## 12. AI

| Feature | DD | BK | TP | AN | DF | DS |
| --- | :-: | :-: | :-: | :-: | :-: | :-: |
| Chat about the database | | $ | ✓ | | ✓ | ✓ |
| Generate, explain or fix SQL | | $ | ✓ | | ✓ | ✓ |
| Runs SQL with approval | | $ | ✓ | | ✓ | |
| Own API key | | $ | ✓ | | ✓ | ✓ |
| Inline suggestions | | | ✓ | | | |
| MCP server | | | ✓ | | | |

## 13. App and collaboration

| Feature | DD | BK | TP | AN | DF | DS |
| --- | :-: | :-: | :-: | :-: | :-: | :-: |
| Tabs restored after restart | ✓ | ✓ | ✓ | ✓ | | |
| Split panes | | | ✓ | β | | |
| Rebindable shortcuts | ✓ | ✓ | ✓ | ✓ | | |
| Light and dark themes | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |
| Theme import or gallery | ✓ | ✓ | ✓ | β | | |
| Command-line tool | | | ✓ | | ✓ | ◐ |
| Plugins | ◐ | ✓ | ✓ | | | |
| Several interface languages | | | ✓ | ✓ | ✓ | |
| Screen reader support stated | | | | β | | |
| Sync of connections and queries | | $ | $ | | | |
| Team sharing | | $ | $ | | | |
| In-app update or check | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |
