# Progress Handoff

## Previous Session: December 15, 2025

### Summary

- Refactored site creation to use `wp-cli` for WordPress operations
- Added CLI flags for non-interactive site creation (`--db-root-password`, `--admin-password`, `-y`, etc.)
- Implemented site deletion with database, nginx config, hosts file cleanup
- Added site list and site info commands
- Updated Nginx config to use `C:\ProgramData\nginx\sites\{sitename}\` structure
- Added automatic hosts file management for `.local` domains
- Added all site commands to interactive menu

### Current State

- `wsv` without arguments shows interactive menu with all operations
- All stack commands work correctly (`wsv stack status/start/stop/restart`)
- Site management commands fully implemented:
  - `wsv site list` - List all sites
  - `wsv site info <name>` - Show site details
  - `wsv site create <name>` - Create WordPress site
  - `wsv site delete <name>` - Delete site completely

### Key Files

- `src/commands/site/site-create.js` - Site creation with wp-cli integration
- `src/commands/site/site-delete.js` - Site deletion
- `src/commands/site/site-list.js` - List sites
- `src/commands/site/site-info.js` - Show site info
- `src/utils/mysql-util.js` - MySQL utilities (create/drop database/user)
- `src/utils/nginx-util.js` - Nginx config management
- `src/utils/hosts-util.js` - Hosts file management
- `src/utils/wp-util.js` - WordPress CLI wrapper

### Tool Decision

- **wp-cli** used for WordPress operations (download, config, install)
- **mysql CLI** used for database operations
- **ky** available but not currently used (wp-cli handles downloads)

### Known Issues

1. **Hosts file requires admin privileges** - Site creation may fail silently or crash if user lacks admin rights
2. **MySQL password prompting** - Currently prompts each time, no secure storage mechanism

### Next Session Tasks

1. Improve `etc/hosts` file handling with proper admin privilege detection and interactive fallback options
2. Research and document MySQL password handling options (credential manager, biometric, config files, etc.)
