# Progress Handoff

## Previous Session: README command coverage audit (2026-11-18)

### Summary

Audited every command and option listed in `README.md` against the code.
All commands are routed in `index.js` / `src/cli/handlers.js` and implemented:
`stack status|start|stop|restart|install [--force]`, `site list|info|create|delete`
(with all listed options), `config mysql-password [--delete]`, `--help`, `--version`,
and the interactive menu.

One partial gap was found and fixed in `wsv site create`:

- In interactive mode (no `-y`), `--admin-user` and `--admin-email` were silently
  ignored: the prompts always ran and overwrote the flag values. Prompts are now
  skipped when the flag is given.
- `--admin-email` / `--admin-user` flag values were never validated. They are now
  validated up front (before anything is created) and the command exits with an error
  on invalid input. Email validation in the prompt was also tightened (`x@y` pattern,
  no whitespace).

### Files Modified (Current Session)

- `src/commands/site/site-create.js`

### Verification

- `wsv --version`, `wsv stack status`, `wsv site list`, `wsv site info <missing>` work.
- `wsv site create zz-test --admin-email bad-email -y` → "Invalid --admin-email", nothing created.
- `wsv site create zz-test --admin-user "bad<user" -y` → "Invalid --admin-user", nothing created.
- Full end-to-end interactive create was not run (needs manual prompts + UAC for hosts file).
