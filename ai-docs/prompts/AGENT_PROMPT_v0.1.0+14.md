# Agent Prompt

## Instructions for Next AI Agent

> [!IMPORTANT]
> Read `.windsurfrules` first - it contains global project rules and conventions.

### Task: Add Environment Variable Support

Replace hardcoded configuration values in `src/config.js` with `.env` file support.

### Requirements

1. **Create `.env.example`** - Document all configuration variables with example/default values
2. **Create `.env`** - Copy with actual values (already in `.gitignore`)
3. **Update `src/config.js`** - Load values from `process.env` with fallback defaults

### Current Hardcoded Values in `src/config.js`

| Config           | Current Value                  | Suggested Env Variable |
| ---------------- | ------------------------------ | ---------------------- |
| Nginx path       | `C:/tools/nginx/nginx-default` | `NGINX_PATH`           |
| PHP path         | `C:/tools/php/php-default`     | `PHP_PATH`             |
| Document root    | `C:/www`                       | `DOCUMENT_ROOT`        |
| RunHiddenConsole | `C:/bin/RunHiddenConsole.exe`  | `HIDDEN_CONSOLE_PATH`  |

### Considerations

- Node.js 24+ supports `.env` natively with `--env-file` flag, but this project uses `node ./index.js` directly
- Consider using `dotenv` package OR native `--env-file` flag
- Provide sensible defaults matching current hardcoded values
- Keep existing config structure for backward compatibility
- Only Windows paths need to be configurable (Linux paths are not actively used)
