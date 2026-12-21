# Agent Prompt

## Context

Review `ai-docs/progress-handoffs/PROGRESS_HANDOFF.md` for previous session context and current project state.

Review `ai-docs/research/MYSQL_PASSWORD_HANDLING.md` for the research on MySQL password handling options.

## Tasks

### Task: Implement MySQL Password Storage with Keytar

Implement secure MySQL root password storage using the `keytar` npm package for OS-level encryption.

**Requirements:**

1. **One-Time Setup Command**
   - Create `wsv config mysql-password` command (or similar)
   - Prompt user to enter MySQL root password securely (masked input)
   - Store password in Windows Credential Manager via `keytar`
   - Confirm successful storage to user

2. **Password Retrieval with OS Authentication**
   - When any process requires MySQL password (site create, site delete, etc.):
     - Retrieve password from `keytar` storage
     - Windows will automatically prompt for Windows Hello / PIN authentication
     - If no stored password found, fall back to interactive prompt with option to save
   - Update `src/utils/mysql-util.js` to use this new credential flow

3. **Password Reset/Change Command**
   - Allow user to re-set or change stored password via same command
   - If password already exists, confirm overwrite before proceeding
   - Same flow as initial setup

4. **Fallback Handling**
   - If `keytar` is not available or fails, fall back to interactive prompting
   - Support existing CLI flag `--db-root-password` as highest priority override
   - Support environment variable `WSV_MYSQL_ROOT_PASSWORD` as secondary override

**Implementation Notes:**

- Install `keytar` package: `pnpm add keytar`
- Service name for keytar: `wsv`
- Account name for keytar: `mysql-root`
- Handle native module compilation requirements gracefully

**Reference Files:**

- `ai-docs/research/MYSQL_PASSWORD_HANDLING.md` - Research document with keytar API examples
- `src/utils/mysql-util.js` - MySQL utilities to update
- `src/commands/site/site-create.js` - Site creation flow using MySQL password
- `src/commands/site/site-delete.js` - Site deletion flow using MySQL password

**Acceptance Criteria:**

- [ ] `wsv config mysql-password` command works for initial setup
- [ ] `wsv config mysql-password` command works for password reset
- [ ] Site creation uses stored password with OS authentication prompt
- [ ] Site deletion uses stored password with OS authentication prompt
- [ ] Fallback to interactive prompt works when no stored password
- [ ] CLI flag and env var overrides still work
