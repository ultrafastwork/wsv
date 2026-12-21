# Progress Handoff

## Previous Session: Move stack catalog to JSON

### Summary

Moved stack release data (version, download URL, SHA-256) out of `src/config.js` into a JSON catalog, `src/stacks.json`, modelled loosely on an apt package index but kept in the repo (git pull is the update channel; no remote repository or signing needed).

- Each stack has `default` plus a `versions` list, so multiple releases can be listed per stack.
- `src/config.js` imports the catalog (`with { type: "json" }`), resolves each stack's default release and validates it at load: version format, HTTPS-only URL, 64-char lowercase hex `sha256`, and that `default` matches a listed release.
- `config.stacks` keeps the same shape (`version`, `downloadUrl`, `sha256`, ...), so no consumers changed.

### Files Modified (Current Session)

- `src/stacks.json` (new)
- `src/config.js`
- `README.md`
- `ai-docs/prompts/AGENT_PROMPT.md`

### Changes Summary

Verified: `pnpm lint` passes; resolved `config.stacks` values are identical to the previous hard-coded ones; a bad hash, an `http://` URL and a missing default version each fail with a clear `stacks.json:` error; `wsv stack install php` and `wsv stack status` work.

Possible follow-up (not done): let `wsv stack install <stack> <version>` pick any release listed in `stacks.json`.
