# Progress Handoff

## Current Session: Start from an All-in-One WP Migration backup (`.wpress`) — DONE

The previous session (GUI theme "ink") is archived in `PROGRESS_HANDOFF_v0.1.0+52.md`.

### Decisions

- The user picked the agreed follow-up: `.wpress` as a third **Start from** source, through the group-4 import path.
- A `.wpress` holds only `wp-content`, `package.json` and `database.sql`, so wsv downloads the WordPress release `package.json` names (`WordPress.Version`; checksum verified as for new sites; the latest, with a warning, if that release can't be found) and lays the backup's `wp-content` over it. wp-config.php is then written from the sample (the existing "no wp-config.php" path).
- The dump names tables (and the prefixed option/meta keys such as `SERVMASK_PREFIX_user_roles`, `SERVMASK_PREFIX_capabilities`) with the `SERVMASK_PREFIX_` placeholder. wsv puts back the site's own prefix (`Database.Prefix`, checked to `[A-Za-z0-9_]`, default `wp_`) in identifiers and in string values, serialized lengths kept valid.
- Supported: uncompressed and gzip-compressed (`Compression.Enabled`/`Type`: chunks of a big-endian u32 length + zlib data) archives, v1 (no CRC) and v2 (CRC32 in the last 8 bytes of the path field) headers. Refused with a clear error: `Encrypted`/`EncryptedSignature`, bzip2, `multisite.json`. Paths that would leave `wp-content` (`..`, drive/stream `:`, Windows-invalid characters, trailing dot/space) refuse the whole archive; `\` in paths (Windows exports) is taken as `/`.
- GUI: no fourth segment. **Start from → Backup** also takes a `.wpress` (file picker filter, note text); the core detects the kind (`.wpress` name, or a file that isn't zip/tar but reads as a .wpress header).

### Done

- `crates/wsv-core/src/site/wpress.rs` (new): header parsing, index (headers only, bytes skipped), `package.json` (≤ 4 MiB), `check_supported`, `extract` (wp-content files + the dump to staging, progress, zlib chunks), path checks; tests (plain + compressed extraction, refusals, unsafe paths, truncated file, path parts).
- `site/sqldump.rs`: `Pair.bounded` (addresses: boundary check; prefixes: anywhere) and `Pair::prefix`; `Rewrite.prefix` replaces in identifiers/words and values; quick pre-check `may_match` on each pair's first 4 bytes; `scan` accepts a quoted option id (`('1','home',…)`, as the plugin writes); test `replaces_a_table_prefix`.
- `site/source.rs`: `SourceKind::Wpress` ("All-in-One WP Migration backup", JSON `"wpress"`), `check_source` (version from package.json, dump `database.sql` or `--sql`; "no database dump" when exported without one), `fill_wpress`, `Filled.prefix`, shared `staging()`; test `checks_a_wpress_backup`.
- `site/mod.rs` `import_site`: the dump's prefix vs the site's (`PLACEHOLDER_PREFIX` → `Filled.prefix`).
- CLI: `--from` help, a fourth "Start from" prompt choice, the "Start from" line says which WordPress is downloaded.
- GUI: `SourceInfo.wpress`, Backup note/picker filter, the source note and the "What gets created" WordPress cell for a .wpress; headless test `a_site_started_from_a_wpress_backup`.
- README: the `.wpress` bullet and examples.
- Found by the real-plugin test, fixed for every started-from import: the dump is now preceded by `SET SESSION sql_mode = 'NO_AUTO_VALUE_ON_ZERO'` (`sqldump::SESSION_SQL_MODE`, the mode mysqldump's and phpMyAdmin's headers set). The plugin's dump has no such header, and MySQL 8's default mode refused WordPress's zero-date defaults ("ERROR 1067 Invalid default value for 'comment_date'"). A dump that sets its own mode still wins.
- Found on the way, fixed for every download: `fsutil::rename` retries a rename for up to ~4 s while it fails with "access denied" (Windows Defender scanning a just-extracted folder). `install/archive.rs` uses it, so WordPress downloads and stack installs no longer fail with "Could not create …\wordpress: Access is denied" (seen twice in a row this session).

### Verified

- `cargo fmt --check`; clippy `-D warnings` for Windows, `x86_64-unknown-linux-gnu`, `aarch64-apple-darwin`, `x86_64-apple-darwin`; `cargo test --workspace`: core 139 (+4), CLI 7, GUI 12 unit + 23 headless (+1). Core tests in WSL (musl): 134 passed. `cargo tree -p wsv-cli -i tokio` finds none.
- Sandbox end to end (release CLI): a fresh WordPress 7.1.5 site `origin` with a post linking an upload, dumped with mysqldump and packed into `.wpress` files laid out as the plugin writes them (`SERVMASK_PREFIX_` tables and keys, v2 header with a CRC slot, Windows `\` paths, one zlib-chunk-compressed, one plain naming WordPress 6.8.3). `site create migrated --from origin.wpress`: 7.1.5 downloaded, wp-content extracted, tables `wp_*`, `home`/`siteurl` and the post's links moved to `http://migrated.local` (14 values), no `SERVMASK` left, the upload served, the admin logs in and opens Settings (capabilities kept). `--from origin-plain.wpress --file-access site --json`: WordPress 6.8.3, `.user.ini` written, HTTP 200. A non-.wpress and a truncated one are refused before anything is made. Staging folders removed; sandbox sites deleted and services stopped; live Nginx/PHP restarted.
- **A real plugin archive** (user-approved): the plugin (All-in-One WP Migration 7.114 from wordpress.org) in a sandbox site `origin`, exported from PHP (`WP_CLI` defined plus minimal `WP_CLI`/`WP_CLI_Command` stubs, so the controller runs every step inline): v2 headers with a hex CRC32, `SERVMASK_PREFIX_` dump. `site create realmig --from real.wpress` (after the sql_mode fix): tables `wp_*`, no `SERVMASK` in options or usermeta, no old address in posts, the serialized option `s:22` → `s:23`, the upload and the post (feed) on the new address, the admin opens Settings.
- Real window (release GUI, read-only against the live stack, UI Automation + `PrintWindow`): the create form with a `.wpress` under Backup at 1920×1032, 1150 and 800 px (the summary cell shortened to "6.8.3 (downloaded)" after the first look).
- `scripts/bench.ps1 -Installed`: unchanged within noise (`stack status` 35.6 vs 35.2 ms, `stack list` 19.1 vs 18.9, `site list` 18.4 vs 17.8, `--help` 16.7 both).
- After the two fixes, all gates again (fmt, clippy ×4 targets, tests, WSL 134). Global `wsv` and `wsv-gui` reinstalled (PHP stopped and restarted with the global `wsv`). Sandbox: sites deleted, services stopped, hosts file and staging clean; live Nginx/PHP running as found.

### Still to do

- Nothing for `.wpress`. Possible later: bzip2-compressed or password-encrypted archives (AES via the password's SHA-1, per the plugin), if the user needs them.

### Notes

- Running the downloaded plugin's PHP from the command line needs the user's approval (the auto-mode check refused it until the user allowed it in a dialog). The export script and the `.wpress` builder lived in the session scratchpad.
- wordpress.org was slow again (a plain create took 103 s).
- The plugin's source (trunk, 7.114): `lib/vendor/servmask/archiver/class-ai1wm-{archiver,compressor,extractor}.php`, `lib/model/export/class-ai1wm-export-config.php` (package.json keys).
