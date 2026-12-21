# Progress Handoff

## Previous Session: Version switching built into wsv (`stack use` / `stack list` / `install --version`)

### Summary

The standalone `C:\tools\php-use.ps1` from the previous session is replaced by wsv commands that reuse the existing install/activation code. The script has been deleted.

- **`wsv stack install <stack> --version <ver>`**: installs any catalog release, given exactly or as a prefix (`8.4` means the newest 8.4.x).
  - If wsv already downloaded that version (its versioned folder has the `.wsv-version` marker), the folder is reused. `--force` downloads it again.
- **`wsv stack use <stack> [version]`**: activates an installed `<stack>-X.Y.Z` folder without downloading. With no version, it activates the catalog default.
  - It shares `activateStack()` with install: backup, config/data carry-over, rollback on failure, stop/start.
  - After a successful switch, the `-default.bak-*` is deleted only if it is byte-identical (SHA-256 per file) to the previous version's folder. MySQL backups are never deleted.
- **`wsv stack list [stack]`**: shows catalog and installed versions, marks the active one with `*`, and tags the default and versions that aren't in the catalog.
- **MySQL**: `assertCanActivate()` refuses a switch while mysqld is running (this check existed before) and refuses any move to an older version, because `data/` may already be upgraded.
- **`reconcilePhpIni()` now works in both directions**:
  - It re-enables `; disabled by wsv:` lines when the extension is available again.
  - On PHP < 8.5 it adds `zend_extension=opcache` if nothing loads OPcache.
  - It points a sibling-version `extension_dir` back at `php-default/ext`.
- **`config.js`** validates every catalog release (HTTPS, sha256 format, no duplicate versions) and exposes `stacks.<name>.releases`, newest first.

### Verification

- `pnpm lint` (tsc) passes.
- Round trip with workers running: PHP 8.6 → 8.4 → 8.2 → 8.6 → 8.4 → 8.6.
  - Each step: correct `php -v`, OPcache loaded, 0 startup warnings, 4 php-cgi workers from php-default.
  - Afterwards `php.ini` is identical to before, apart from the version text in the wsv comments.
- OPcache insertion was tested after removing the line from php.ini.
- Backup pruning: deleted when identical; kept when an extra file was present in php-default.
- `install --version 8.2`: real download, checksum verified, extract, activate. `install --version 8.5` reused the already-downloaded folder.
- Error paths checked:
  - unknown or invalid version
  - not installed but in the catalog (prints the install hint)
  - missing stack name
  - already active
- Cleanup:
  - All test backups were verified identical to their version folders, then removed.
  - The `php.ini` files written into versioned folders last session were removed, so those folders are pristine.
  - `.wsv-version` markers were written for the manually extracted folders.

### Files Modified (Current Session)

- New: `src/commands/stack/use.js`, `src/commands/stack/list.js`, `src/utils/version-util.js`, `src/utils/stack-version-util.js`
- Modified: `src/commands/stack/install.js`, `src/commands/stack/index.js`, `src/cli/handlers.js`, `src/cli/help.js`, `src/config.js`
- Docs: `README.md` ("Switching Versions" section), `AGENTS.md`, `.windsurfrules`
- Outside repo: deleted `C:\tools\php-use.ps1`

### Open Items

- `php.ini` `error_log` points to `C:\ProgramData\php\`, which does not exist.
- The User PATH has stale `C:\tools\php-default` and `C:\tools\nginx-default\bin`.
- Not deleted, pending the user's decision: `php-default.bak-20261118T114434`, `php-default.bak-20261121` (8.5.12), `php-8.5.12`, `php-8.4.21`, old zips.
- The interactive menu (`src/menus/stack-menu.js`) has no list/use entries yet. It has no install entry either.
