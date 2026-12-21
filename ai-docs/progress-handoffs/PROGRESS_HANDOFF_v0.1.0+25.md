# Progress Handoff

## Previous Session: `config mysql-password` applies password to MySQL (2026-11-18)

### Summary

- Bug: `wsv config mysql-password` only stored the password in Credential Manager; it never changed MySQL's root password, so a newly chosen password didn't work (user hit this).
- Now the command verifies the password against the running MySQL; if MySQL uses a different one, it finds the current root password (previously stored → env var → empty → prompt), asks to confirm, runs `ALTER USER root@localhost`, and only then stores it. If MySQL isn't running it asks whether to save anyway.
- Security: `runMySQL` now sends SQL via stdin instead of `-e` (ALTER USER contains the password; args are visible in the process list).
- Applied the user's stored password to the new MySQL 8.4.13 (`mysql-default`, temporarily on port 3307): login verified, empty password rejected. The old `MySQL` service (C:\ProgramData\MySQL) was NOT changed — it still has an empty root password and is still running.

### PENDING (user, admin terminal)

`net stop MySQL` and `sc.exe config MySQL start= disabled`, then `wsv stack start mysql`. Until then wsv talks to the old service, where the stored password does not work.

### Files Modified (Current Session)

- `src/commands/config/config-mysql-password.js` — sync password to server
- `src/utils/mysql-util.js` — SQL via stdin, `setRootPassword`
- `src/cli/help.js`, `README.md` — command description

### Changes Summary

`config mysql-password` now really sets the MySQL root password; SQL never goes on a command line.
