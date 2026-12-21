# db-studio: feature list

| | |
| --- | --- |
| Repository | <https://github.com/husamql3/db-studio> |
| Read at | commit `0e758c6` (2026-11-15); latest release v2.2.1 (2026-11-04) |
| Built with | TypeScript, React, Node server; Electron desktop app |
| Platforms | `npx` in the browser, Docker, desktop app for Windows x64, macOS, Linux x64 |
| License | Apache-2.0; no paid tier |
| Sources | README, <https://dbstudio.sh> docs and roadmap, release notes, parts of the source |

The site's roadmap marks 49 of 77 items as shipped. Items it marks planned are left out, or listed at the end.

## Databases

- PostgreSQL, CockroachDB, MySQL, MariaDB, TiDB, SQL Server, Oracle, SQLite, Turso/libSQL, Cloudflare D1, DuckDB, MongoDB, Redis (Valkey too), ClickHouse

## Connections

- `DATABASE_URL` from the nearest `.env`, the environment, a flag, or a pasted URL
- Saved connections: filter, rename, color, delete, switch; shared by CLI and desktop app
- Read-only connections, enforced by the database
- Each browser tab keeps its own connection; switch databases and schemas
- Connection check from the command line
- Saved connections are kept in a JSON file that only the user can read
- Network access off by default; password and allowed hosts when on

## Explorer

- Searchable table list with row counts (estimates on large tables), schema selector
- Create, rename and delete tables; copy table structure as SQL
- Saved queries in folders, favorites, duplicate, rename

## SQL editor

- Monaco editor with highlighting, completion and formatting; tab size, font size, word wrap
- Save queries; recent history
- Generate, optimize and fix with AI
- MongoDB queries as JSON objects; Redis console in the style of redis-cli

## Data grid

- Virtualized grid with inline editors per type (JSON, date, enum, boolean, foreign key)
- Filter (`=`, `!=`, comparisons, like, ilike, is and negations), sort, page
- Hide and reorder columns, saved per table; resize
- Live mode: refresh every second and highlight changed rows and cells (all but MongoDB and Redis)
- Row details sheet, editable, with keyboard navigation and unsaved guard
- Select ranges, copy with headers, paste from a spreadsheet with a preview
- Review unsaved edits, revert one, undo; set NULL, empty or default
- Copy row as JSON or `INSERT`; duplicate row
- Foreign key drawer and picker; force delete of dependent rows
- MongoDB document cards

## Records, import and export

- Type-aware add form
- Bulk insert from CSV, Excel or JSON
- Export a table as CSV, Excel or JSON; export query results

## Schema

- Create tables with foreign keys; add, edit, rename and drop columns
- Indexes tab: create (order, unique, PostgreSQL method), drop, inspect
- Visualizer: ER diagram with minimap and highlighting
- Functions and procedures listed

## Server

- Logs tab: live server logs with levels, search and wrapping

## Redis

- Key browser with strings, hashes, lists, sets, sorted sets, streams; create, rename, edit, delete; TTL presets and countdown; memory use

## AI

- Chat about the selected database; schema sharing can be turned off; row values are not included in the schema it sends
- Own key for Gemini, OpenAI, Anthropic, Grok or OpenRouter; hosted Gemini limited to 3 messages a day

## App

- Command palette; light, dark and system themes
- Anonymous usage data, on by default, can be turned off
- Desktop updates on Windows and with the AppImage

## Planned, not shipped

SSH tunnels and TLS options, explain plans, safe query mode with transactions, structure import/export, join generation from the diagram, comparing data, schema diff, charts, query workspace with variables.
