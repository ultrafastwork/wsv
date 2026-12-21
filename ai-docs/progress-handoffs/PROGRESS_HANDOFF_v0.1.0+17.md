# Progress Handoff

## Previous Session: January 5, 2026

### Summary

Refactored `src/config.js` and implemented stack installation command.
See archived `PROGRESS_HANDOFF_v0.1.0+15.md` for previous session details.

### Files Modified (Current Session)

**Configuration Cleanup:**

- `src/config.js` - Removed `HIDDEN_CONSOLE_PATH`, flattened OS-specific structure
- `.env` - Removed `HIDDEN_CONSOLE_PATH`
- `.env.example` - Removed `HIDDEN_CONSOLE_PATH`

**Consumer Updates:**

- `src/commands/start/start-nginx.js` - Updated config access
- `src/commands/start/start-php.js` - Updated config access
- `src/commands/site/site-create.js` - Updated config access
- `src/commands/site/site-info.js` - Updated config access
- `src/commands/site/site-list.js` - Updated config access
- `src/commands/site/site-delete.js` - Updated config access
- `src/utils/nginx-util.js` - Updated config access

**Stack Installation:**

- `src/commands/stack/install.js` - (NEW) Stack installation command
- `src/commands/stack/index.js` - Added `runStackInstall` export
- `src/cli/handlers.js` - Added install case in `handleStackCommand`
- `src/cli/help.js` - Added `wsv stack install` to usage

### Changes Summary

1. **HIDDEN_CONSOLE_PATH removed** - No longer needed as services run via VBScript
2. **Config flattened** - Changed from `config.stacks.nginx.installPath.windows` to `config.stacks.nginx.installPath`
3. **Stack install command** - New `wsv stack install [nginx|php|mysql]` command that downloads and extracts service binaries
4. **Added lint script** - `pnpm lint` for TypeScript type-checking
5. **Fixed TypeScript types** - Added `@types/adm-zip`, populated `types.ts` with proper interfaces

---

## Current Session: January 18, 2026

### Task

Support empty MySQL root passwords for local development.

### Progress

- Modified `src/utils/credential-util.js` to allow empty strings in `resolveMySQLPassword`.
- Updated `src/commands/site/site-create.js` and `src/commands/site/site-delete.js` to use strict null checks for password validation.
- Updated `src/commands/config/config-mysql-password.js` to allow storing empty passwords.
