# Agent Prompt

## Task: Verify All CLI Commands Work Without Errors

Test and ensure all commands listed in `README.md` work correctly without issues or errors.

### Commands to Test

1. **Help & Version**
   - `wsv --help`
   - `wsv --version`

2. **Stack Status**
   - `wsv stack status`
   - `wsv stack status nginx`
   - `wsv stack status php`
   - `wsv stack status mysql`

3. **Stack Start**
   - `wsv stack start`
   - `wsv stack start nginx`
   - `wsv stack start php`
   - `wsv stack start mysql`

4. **Stack Stop**
   - `wsv stack stop`
   - `wsv stack stop nginx`
   - `wsv stack stop php`
   - `wsv stack stop mysql`

5. **Stack Restart**
   - `wsv stack restart nginx`
   - `wsv stack restart php`
   - `wsv stack restart mysql`

6. **Site Create**
   - `wsv site create test-site`

### Expected Outcome

- All commands execute without errors
- Appropriate success/error messages are displayed using `@clack/prompts`
- Services start/stop/restart correctly on the system
- Fix any issues found during testing
