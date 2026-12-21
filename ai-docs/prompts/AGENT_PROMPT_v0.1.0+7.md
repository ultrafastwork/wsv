# Agent Prompt

## Context

Review `ai-docs/progress-handoffs/PROGRESS_HANDOFF.md` for previous session context and current project state.

## Tasks

### Task 1: Improve etc/hosts File Handling in Site Creation

The site creation script needs better handling for the `etc/hosts` file operations when the user is not running the terminal with admin privileges.

**Requirements:**

- Detect if the terminal has admin privileges before attempting hosts file modification
- If not admin, prompt the user interactively with options:
  - Option to run the hosts modification with elevated privileges (UAC prompt)
  - Option to skip hosts file modification and show manual instructions
  - Option to copy the required hosts entry to clipboard for manual addition
- Handle the user's choice properly and continue/abort gracefully based on feedback
- Ensure the site creation flow doesn't fail silently or crash due to permission issues

**Reference files:**

- `src/utils/hosts-util.js` - Current hosts file management
- `src/commands/site/site-create.js` - Site creation flow

### Task 2: Research MySQL Password Handling Options

Research and present options for handling MySQL password prompting to the user. Investigate the following approaches:

**Options to explore:**

1. **Interactive prompting** - Current approach, prompt each time
2. **Configuration file storage** - Save password in a local config file (with security considerations)
3. **Environment variables** - Use `MYSQL_PWD` or similar
4. **Windows Credential Manager** - Store credentials securely with Windows biometric authentication
5. **Windows Passkey Manager** - Use Windows Hello/passkey with biometric
6. **MySQL option files** - Use `.my.cnf` or `my.ini` for MySQL native credential storage
7. **Other secure storage options** - Any other relevant approaches

**Deliverables:**

- Document pros/cons of each approach
- Recommend the best approach(es) for this project
- If implementing, ensure security best practices are followed
