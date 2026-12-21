# Progress Handoff

## Current Session: WP Studio parity, group 1: free-form names, WordPress version, file access, generated admin password (done)

The user compared WP Studio's "Add site" dialog with wsv's Sites form and asked which features were missing, with the CLI and the GUI on par. I proposed five groups; they asked me to do the first group autonomously:

1. Free-form site name → slug, 5. WordPress version, 8. File access, 9. Generated admin password.

The rest, for later (not started): 2+3 site folder anywhere + custom domain (needs per-site records, e.g. `WSV_DATA_DIR/sites/<slug>.json`, since `site list/info/delete` find sites by scanning the document root), 4 HTTPS (local CA trusted by Windows, per-site certs, `listen 443 ssl`), 7 "Start from" (existing folder / zip + SQL first; Playground blueprints and `.wpress` later), 6 PHP version per site (one PHP pool per version, own ports and upstreams, watchdog per pool).

### Decisions

- **Name → slug** (`site::slug`): a name that is already valid is kept unchanged (case too); otherwise accents are folded (é → e, ß → ss, æ → ae), lowercased, non-alphanumerics become single hyphens, cut to 27 chars. The typed name is the default site title. CLI prints `Site name: my-site (from "My Site")`.
- **WordPress version**: `latest` (default), a branch (`7.0` = its newest release) or an exact release (`7.0.9`), resolved against `https://api.wordpress.org/core/stable-check/1.0/` (only fetched for a non-latest request) before anything is created. Download `https://wordpress.org/wordpress-<v>.zip` + `.sha1`. A chosen version gets `define( 'WP_AUTO_UPDATE_CORE', false );` (inserted before "That's all, stop editing!"). Offered releases = those stable-check doesn't call "insecure" (one per branch). New `wsv site wp-versions` (also in the interactive menu).
- **File access** (`FileAccess::All | Site`): `site` writes `<site>/.user.ini` with `open_basedir = "<site>/;<temp>/"` (forward slashes, trailing separator so `blog/` doesn't allow `blog2`; separator `platform::PATH_LIST_SEPARATOR`). `.user.ini` works with php-cgi (Windows) and php-fpm; php-cgi ignores FastCGI `PHP_VALUE`, so no Nginx change. Nginx already denies dotfiles. `site info` shows it (`FileAccess::of` reads `.user.ini`).
- **Admin password**: an empty one is generated in core (20 chars, unambiguous alphabet) and returned once in `CreateReport.admin_password`. CLI `-y` without a password now runs the installer with a generated one (it used to skip the installer); interactive prompt allows empty = generate. GUI prefills a generated password (shown, label note "Generated"); if the user empties it, core generates one and the success notice stays until dismissed (`Done.keep`).
- **GUI pickers**: NSH's native `popup_menu` can't be driven headless, so the version choice is a segmented control: `Latest (7.1.5)`, the 3 newest older branches, `Other…` (a field; Create is disabled while it is invalid). File access is a segmented `All files | Site folder only`. Releases are loaded by an effect the first time the form opens (`Releases::Unknown/Loading/Loaded/Failed`); on failure Latest and Other still work.

### Done

- `wsv-core/src/site/wordpress.rs`: `Release`, `LATEST`, `validate_version`, `releases`, `resolve_version` (+ `parse_releases`, `offered`, `resolve_in`), versioned `download`, `add_to_config`.
- `wsv-core/src/site/mod.rs`: `slug`, `FileAccess`, `user_ini`, `generate_admin_password`; `CreateOptions.{wp_version, file_access}`; `CreateReport.{wordpress_version, auto_update_core, file_access, admin_password}`; `SiteDetails.file_access`.
- `wsv-core/src/platform/mod.rs`: `PATH_LIST_SEPARATOR`.
- `wsv-cli`: `--wp-version`, `--file-access all|site`, `site wp-versions`, free-form names, prompts for version and file access, output rows (WordPress, PHP files, generated WP pass), `site info` "File access", menu entry.
- `wsv-gui`: `Backend::wordpress_releases`, `NewSite.{wp_version, file_access}`, `Done.keep`, `Store::push_notice/dismiss_later`; Sites form: free-form name, PHP file access row (Site column), WordPress version row (WordPress column), generated password, two more summary cells.
- README updated. Global `wsv` and `wsv-gui` reinstalled (PHP stopped and restarted with the global `wsv` around it).

### Verified

- fmt check; clippy `-D warnings` for Windows, `x86_64-unknown-linux-gnu`, `aarch64-apple-darwin`; `cargo test --workspace` (core 114, GUI headless 12 incl. 2 new); core tests in WSL (musl, 110).
- Sandbox (real Nginx/PHP stopped meanwhile, restored after): `site create "My Test Site" --wp-version 7.0 --file-access site -y` → `my-test-site`, WordPress 7.0.9, auto-updates off, `.user.ini` written, generated password; a probe showed `open_basedir` active (win.ini unreadable, site files and temp fine); logged in to wp-admin with the generated password, dashboard 200, no open_basedir warnings. Default create → 7.1.5, auto-update on. `--wp-version 6.x` / `6.99` and name `!!!` fail before anything is created. Both sites deleted.
- Real window (release build, sandbox env, UI Automation + `PrintWindow`) at 1920×1032, 1150 and 800 px; fixed an overflowing password note and a wrapping version tray (4 → 3 older branches).
- `scripts/bench.ps1`: `stack status` ~31 ms, `site list` ~12 ms.

### Still to do

- Groups 2–5 above, when the user asks.

### Notes

- The GUI capture helper (`gui.ps1`: start with sandbox env, move/size, UIA press/type by AutomationId, `PrintWindow`) lived in the session scratchpad.
