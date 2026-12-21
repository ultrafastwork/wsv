# Antares SQL: feature list

| | |
| --- | --- |
| Repository | <https://github.com/antares-sql/antares> |
| Read at | commit `9be6b5f` (2026-12-01); latest stable v0.7.35 (2025-06-20), latest beta v0.7.36-beta.5 (2026-12-01) |
| Built with | TypeScript, Vue, Electron |
| Platforms | Windows x64, macOS (arm64 in the beta), Linux x64/ARM64 |
| License | MIT; no paid tier |
| Sources | README, changelog, release notes, English interface strings, shortcuts and MySQL feature flags in the source |

**(beta)** marks features new in the 0.7.36 betas.

## Databases

- MySQL/MariaDB, PostgreSQL, SQLite, Firebird SQL, SQL Server **(beta)**

## Connections

- Several connections at the same time
- Form or connection string; test; ask for credentials on connect; cancel while connecting
- Folders, colors, icons (custom SVG), labels; pin; search in all connections, sorted by last use
- Export/import connections encrypted with a password
- SSL: key, certificate, CA, ciphers, passphrase, untrusted connections
- SSH tunnel with keep-alive, shared by all tabs **(beta)**
- Read-only mode; single-connection mode for MySQL
- SQL Server sign-in with NTLM or Microsoft Entra ID **(beta)**
- Dropped connections reopened automatically **(beta)**

## Explorer

- Tables, views, materialized views, triggers, routines, functions, trigger functions, schedulers (events), types **(beta)**
- Search elements and schemas; table sizes for MySQL; copy names
- Create, edit and drop databases and schemas; switch database

## SQL editor

- Highlighting per engine, completion of objects, keywords, snippets and columns after `table.` (rebuilt in beta)
- Run the tab, the selection, or the statement under the cursor **(beta)**
- Format, clear, kill query; query duration and affected rows
- Auto or manual commit, with commit and rollback
- History of the last 1000 queries, searchable
- Scratchpad: saved queries, notes (Markdown) and to-dos, with tags, archive and names **(beta)**
- Open, save and save as files, with a reminder for unsaved ones
- Multiple result sets; result row limit with a badge **(beta)**

## Data grid

- Page, sort, auto refresh, filter (`=`, `!=`, `<`, `>`, `IN`, `LIKE`, `RLIKE`, `BETWEEN`, null and their negations)
- Filter popover with chips, per-condition switch, filter by cell value, raw `WHERE` **(beta)**
- Hide columns **(beta)**; follow a foreign key **(beta)**
- Edit cells inline, or in an editor dialog for text, JSON, HTML, XML; blob view, upload and download
- Insert, duplicate, delete rows; set NULL; fill a cell with random values or a UUID
- Foreign key and enum selects in cells
- Copy rows as JSON, CSV, HTML table, PHP array, `INSERT`; Markdown **(beta)**
- Export as JSON, CSV, PHP array, SQL `INSERT` (in chunks), Markdown **(beta)**; delimiter, terminator and quote options

## Fake data

- Table filler: insert many rows of generated data by type and language (Faker: address, commerce, company, date, finance, internet, names, phone and more)

## Schema

- Visual create and alter table: fields, order, type, default, collation, engine, comment, auto-increment
- Indexes (column order; partial indexes **(beta)**), foreign keys, check constraints
- Duplicate, empty and drop tables; DDL view
- Create, edit and drop views, materialized views, triggers, routines, functions, schedulers, with parameters, definer and security options; run routines
- PostgreSQL enum, composite, domain and range types **(beta)**
- Schema diagram: pan, zoom, drag, highlight relations, SVG export **(beta)**

## Server

- Process list with auto refresh and kill
- User management: accounts, roles, privileges, locks, limits **(beta)**

## Import and export

- Export a schema or tables as SQL: structure, data, drop, per-object choices, chunk size, ZIP
- Import SQL dumps with progress, errors and cancel
- MySQL and PostgreSQL; SQLite, Firebird and SQL Server **(beta)**

## App

- Tabs: pin temporary, reorder, close left/right/others; split groups **(beta)**; session restored
- Editable shortcuts
- Light and dark; theme gallery, theme import/export, text size **(beta)**
- Debug console with executed queries
- More than 20 languages; right-to-left layout **(beta)**
- Keyboard and screen reader support **(beta)**
- Updates with a beta channel; several app instances
