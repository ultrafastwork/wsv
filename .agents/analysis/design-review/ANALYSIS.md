# WSV desktop app vs. WordPress Studio: design review

Date: 2026-12-21. WSV `wsv-gui` v0.2.0 (NSH 0.10.1). WordPress Studio 2.7.1 (Electron).

The screenshots are in `studio/` and `wsv/` next to this file. WSV was imaged with `PrintWindow` (window only), sized to 1920×1032 and 1000×800. Studio was sized the same and imaged with `PrintWindow` while in front (it stops painting when it's covered).

- Live stack (only MySQL running at the start; put back that way): `wsv-01`–`wsv-21`.
- Sandbox stack (`sandbox-env.ps1`, two demo sites, six services): `wsv-22`–`wsv-27`.
- Studio: MapSteps was the selected site; nothing was created, edited or published.

Limits of the evidence:
- **Studio's running state** never finished painting. MapSteps stayed on "Starting MapSteps" for over two minutes (`studio-15`), so this review uses the starting and stopped states only.
- **Studio's main menu** (⋮) is a native popup, and `PrintWindow` doesn't capture it. It holds the classic menu bar: WordPress Studio, File, Edit, View, Help.
- **Publish** needs a WordPress.com login, so its flow wasn't opened.
- **Studio's empty state** wasn't seen because the user has eight sites.

---

## 1. Information architecture

| | WSV | Studio |
|---|---|---|
| Navigation model | **Page-centric.** Five fixed pages in the sidebar: Dashboard, Sites, Stack, Logs, Settings (`wsv-01`). | **Object-centric.** The sidebar *is* the site list (`studio-01`). There are no pages: everything else is a dropdown, panel or modal around the selected site. |
| Depth | 2 levels: page, then a tab or inline expansion (Stack tabs `wsv-03`, site Details `wsv-24`). | 1 level plus overlays: site, then site menu (`studio-03`), settings modal (`studio-04`) or add-site modal (`studio-07`). |
| Where the primary actions live | Inside page bodies. "Start all" sits in a hero card (`wsv-01`); each service card has Start/Stop/Restart (×4–6 cards); "New site" is top-right of Sites (`wsv-02`). | **Header, right side:** Publish, start/restart, panel toggle. **Site header dropdown:** Start, Open in, Admin, Settings, Duplicate, Export, Delete, with shortcuts (`studio-03`). **Row hover:** edit and play icons (`studio-01`). |
| Settings | A page (`wsv-05`). Per-service settings are on the Stack page instead, which the subtitle has to explain. | One modal with **App \| Site** scope tabs, a search field and a left nav (`studio-04`, `studio-11`). App and site settings sit side by side but are clearly scoped. |

**Findings**
- **WSV shows services twice.** Dashboard cards (`wsv-01`) and Stack tabs (`wsv-03`) repeat the same card with the same three buttons. The Dashboard gear jumps to Stack. Users learn two places for one thing.
- **WSV's sites are cut off from what serves them.** A site row (`wsv-23`) doesn't say whether Nginx/PHP/MySQL are up, so it may not load. On the Dashboard you can't see or open any site. Studio's whole UI hangs off the site, and its state (play → spinner) shows right in the list row (`studio-15`).
- **Studio's scoped settings modal is a better model than WSV's split.** WSV splits settings across Settings and Stack. Studio has one modal with App | Site scopes. In WSV the scopes would be **App** (updates, wsvd, HTTPS CA, locations) and **Service** (config files, versions).

## 2. Layout structure

**WSV** (`wsv-01`, `wsv-06`):
- **Sidebar:** a 232 px rail with brand, "MENU" label, 5 items, and a footer with a "1/4 running" dot and the version.
- **Content:** one scroll column with `px_8`, a page title at 24 px plus a subtitle line, then full-width cards.
- **No max width:**
  - At 1920 px the Dashboard fills one row with four cards and leaves about 450 px empty below (`wsv-01`).
  - Site rows stretch to 1600 px, so the six action buttons sit 900 px away from the site name (`wsv-23`).
  - The Stack Versions list does the same (`wsv-17`).
- **Job bar:** it is inserted *above* the page and pushes everything down about 85 px while a job runs (`wsv-11` vs `wsv-01`). That layout shift moves the buttons you just clicked.
- **Notices:** they dock at the bottom of the content column as full-width banners (`wsv-27`), far from the card that failed.
- **At 1000 px** it degrades acceptably (`wsv-06`, `wsv-26`): cards go 2-up and site actions wrap to a second row. But the sidebar still takes 24 % of the width and can't collapse.

**Studio** (`studio-01`, `studio-10`, `studio-16`):
- **Three regions:** a sidebar (~268 px) of sites, a 48 px header strip over the content, then content split into a narrow left column (preview plus composer) and a wide right "canvas" holding a centered action panel.
- **The header carries context:** the site name is a switcher dropdown at left, and the primary actions are at right, next to the caption buttons.
- **Collapsible sidebar** with a toggle in the header (`studio-16`).
- **Overlays don't reflow the page.** Modals are centered, ~900×620, over a dimmed backdrop (`studio-04`, `studio-07`). Toasts sit bottom-right (`studio-02`).
- **Weakness:** at 1920 px the canvas is mostly empty dotted space, and the useful panel is four rows in the middle (`studio-01`). Studio doesn't use wide space well either. It simply has little to show.

## 3. Visual language

| | WSV (ink) | Studio |
|---|---|---|
| Base | #070707 window, #0b0b0b sidebar, #0d0d0d cards. Surfaces are 1–2 % apart, so cards are told apart **only by hairlines** (#1b1b1b). | About #1b1b1b window, #202020 sidebar, **filled groups** about #2a2a2a with 12 px radius (`studio-04`). It uses surfaces, not hairlines. |
| Accent | Violet #5b21b6 fill. It is used for **every** Start button (4–6 per screen), Install buttons (up to 5 per screen, `wsv-17`), checkboxes, progress and the nav icon. | Blue #3858e9 only on toggles, the one "Create site" button and the send button. The header primary (Publish) is a **white** pill (`studio-01`). |
| Type | 24 px semibold page titles, 14 px body, uppercase tracked section labels ("MENU", "LOCAL STACK", "SERVICES", "YOUR SITES"), mono for ports/pids/paths. | 14–15 px everywhere, sentence-case group titles ("Site details", "Local address"), no page titles (the header names the site), **row pattern**: label + one-line description at left, control at right (`studio-05`, `studio-12`). |
| Density | Generous: card padding 20 px, 36–40 px buttons, many outlined buttons per card. | Compact: 34 px sidebar rows, 32 px controls, a single action per row. |
| Icons | Lucide-style stroke icons in every button, plus 2-letter tiles (NG, PHP, MY) as service avatars. | Stroke icons, a globe per site, keyboard hint chips (B / A / D / E) beside each action (`studio-01`). |

**Findings**
- **WSV overuses its accent.** The theme says "one violet accent", but the screen shows violet on every card. With disabled Starts drawn at 40 % violet (`wsv-12`), the accent reads as noise rather than "the main action".
- **Disabled buttons are visible clutter.** A running service shows a faded Start next to Stop; a stopped one shows a faded Stop (`wsv-01`). Studio shows only the applicable action (play *or* spinner).
- **Hairline-only surfaces are calm but flat.** It is hard to see grouping at a glance (`wsv-05`). Studio's filled groups read faster, but they break the ink theme (see §8).

## 4. Status and feedback

| State | WSV | Studio |
|---|---|---|
| Running / stopped | Pills (green Running, grey Stopped, amber Not installed) on each card (`wsv-12`). A sidebar footer dot plus "n/m running". A tray dot in 3 colors and a menu with check marks (`wsv-21`). | A play icon (stopped) vs a spinner (starting) in the **list row** and the header. The composer line says "Starting MapSteps" (`studio-15`). The running state wasn't seen (see the evidence limits above). |
| Busy / job | A full-width job card with title, step text and an accent progress bar, inserted above the page (`wsv-11`). All buttons are disabled meanwhile. | An inline spinner where the action was. Nothing else moves. |
| Error | Two layers: an amber issue box *inside the card* (`wsv-27`, Valkey), plus a red notice banner at the bottom of the page with a `fix:` command. | A toast bottom-right: "nginx is using port 80" plus an inline **Close and retry** action plus ×. It is compact, but it has no detail on *which* program holds the port (`studio-02`). |
| Success | **None.** Stopping three services gave no confirmation (`wsv-20`). Only the pills change. | None seen either. Toasts are reserved for problems. |
| Config test | An inline result card with output in a well (`wsv-13`). This is good. | n/a |

**Findings**
- **WSV's error content is better** (cause, PID, path and an exact fix command). **Studio's error placement is better**: a toast near the corner with a one-click remedy.
- **Combine them:** a toast with WSV's message, a one-click action ("Stop Redis and start Valkey") and "Copy fix command".
- **The job bar should not reflow the page.** Show progress where the action was (the row or card), and in a fixed status strip.

## 5. Common workflows (clicks from app open)

| Task | WSV | Studio | Notes |
|---|---|---|---|
| Start the stack | **1** (Dashboard › Start all, `wsv-01`); tray: 2 (right-click › Start all) | n/a (per site): 1–2 (row play, or select › header play) | WSV is already fast. The issue is the layout shift that follows. |
| Stop one service | 1 (card Stop) | n/a | Fine. |
| Create a site | 4: Sites › New site › type name › Create site (`wsv-14`). The form is inline and long: 2 columns, about 14 controls visible | 4: + › Blank site › type name › Create site (`studio-07`, `studio-08`). 2 steps in a modal, 3 visible fields, Advanced collapsed (`studio-09`) | Same count. Studio feels lighter because the first step is "where from" and the rest is hidden. WSV shows everything at once, *including* Advanced when opened (`wsv-15`). |
| Open a site in the browser | 2: Sites › Open | 2–3: Site menu › Open in › Browser; Admin is 1 key (A) once selected | WSV can't open a site from the Dashboard or tray. |
| Switch the global PHP version | 3: Stack › PHP tab › Activate on a row (`wsv-17`) | n/a (per site) | Fine, but the list mixes Install, Install only and Activate with equal weight. |
| Pin a site's PHP | 3: Sites › "PHP 8.4" › pick (`wsv-25`) | 5: Site menu › Settings › Development › PHP dropdown › pick (`studio-05`) | WSV is faster here; keep it. |
| See why something failed | 0–1: inline issue plus notice (`wsv-27`) | 0: toast | Both are fine. WSV has better content. |

## 6. Empty, first-run and error states

- **WSV Sites, empty** (`wsv-02`): a 130 px card with a globe and "No sites yet." It offers no action (New site is far away at top-right) and no hint about what a site gets.
- **WSV Mailpit, not installed** (`wsv-19`): this is good. It shows a "Not installed" pill, "Nothing to configure yet: install it below first", and a single Install. But Start/Stop/Restart and Logs are still drawn (disabled) above it.
- **WSV Settings › Supervisor** (`wsv-05`): "wsvd isn't running, so nothing is recorded" sits in a large empty card.
- **Studio:** no empty state was seen (it has sites). While starting, the canvas shows a centered WordPress mark (`studio-15`). The add-site modal doubles as the first-run chooser (New / Existing / Import / Blueprints, `studio-07`).
- **Errors:** see §4. WSV's MySQL "other install running" message is clear, but it appears only in the CLI and on the card.

## 7. NSH 0.10.1: what the recommendations rely on

These were checked in the crate sources (`~/.cargo/registry/src/*/nsh-{core,base}-0.10.1`), not by analogy:

- `nsh_core::element::overlay()` (host.rs:301): a fixed box over the root view. Use it for a centered modal with a backdrop and for a corner toast stack. `.absolute().inset_0()` covers the surface.
- `nsh_base::{Menu, ContextMenu, menu_item, submenu}` (menu.rs): dropdown and row context menus.
- `nsh_base::{Popover, Tooltip, Sheet}`: anchored panels and hints. `Sheet` is an edge panel over a backdrop.
- `nsh_base::{Toast, ToastStack, ToastManager}` (toast/): toast lifecycle (timeouts, pause, exit motion), with no look of its own.
- `nsh_base::{h_resizable, ResizablePanel, ResizeHandle}` (resizable/): a resizable sidebar.
- `nsh_base::Collapsible`: Advanced sections.
- `nsh_core::element::ambient::on_key(keystroke, handler)` (ambient.rs:1957): app-level keyboard shortcuts, for Studio-style key hints.
- The CSS grid is already used (`grid_template_columns`), and so are `dynamic`/`when`/`each`.

The app itself already uses `window_drag`, `title_bar()` insets, `selected_style`, `transition` and `test_id`.

None of the recommendations need WebView2, QuickJS or wgpu, so `default-features = false` stays.

## 8. The ink theme: checks

Ink means near-black surfaces, 1 px hairlines, one violet accent, a gradient only on the brand mark, and no shadows.

| Idea from Studio | Verdict |
|---|---|
| Object-centric sidebar, header with context switcher, row hover actions, key hints, two-step add-site modal, scoped settings modal, corner toasts | **Fits ink.** Draw it with existing tokens: hairline borders, `SURFACE`/`RAISED` fills, no shadow. |
| Filled grouped rows (#2a2a2a groups) | **Breaks "hairlines over surfaces" if copied literally.** Ink-compatible version: group rows with `SURFACE` fill + `BORDER` hairline (what cards do now) and **hairline dividers between rows**. Don't lighten the palette. |
| White primary pill (Publish) | **Breaks "one violet accent"**, so don't adopt it. Use the violet `ACCENT` fill for the *one* primary action per view. |
| Dotted canvas background | **Breaks the calm ink look**, so don't adopt it. |
| Toast / modal elevation | Studio uses a soft shadow. Ink has **no shadows**, so use an opaque `SURFACE` fill + `BORDER_STRONG` hairline + a 60 % `BG` backdrop. |
| Blue accent | Not adopted; violet stays. |

---

## Keep from WSV

1. **The ink palette and tokens** (`ui/theme.rs`): near-black, hairlines, violet, OK/WARN/BAD/IDLE state colors.
2. **Monospace metadata lines** (`port 80 · pids 15940 +1 · up 7s`): dense, scannable, honest (`wsv-12`).
3. **Error content**: the cause, the culprit process with its PID and path, and the exact `fix:` command (`wsv-27`).
4. **The tray menu** (`wsv-21`): per-service check marks, Start/Stop all, Open, Quit.
5. **The live preview in the create form** ("Opens at http://…", "What gets created", `wsv-14`/`wsv-15`).
6. **Fast per-site PHP pinning** (3 clicks, `wsv-25`) and the **Versions list** semantics (Install / Install only / Activate).
7. **The Logs page** (`wsv-04`): service tabs plus file tabs, Follow, Open file, Show in folder.
8. **The Nginx config test** with output in a well (`wsv-13`).
9. **Test ids on every control** (UI Automation drives the real window).

## Adopt from Studio

1. **An object list in the sidebar.** Sites (and services) are rows with a live status glyph and hover actions (play/stop, open), and the selection drives the content (`studio-01`).
2. **A context header.** It has the selected object's name (a switcher dropdown) at left and that object's primary actions at right. It replaces page titles plus subtitles.
3. **One menu per object** (site menu, `studio-03`). Open, Open admin, Folder, Details, HTTPS, PHP, Export and Delete move there, with Delete last and red. Rows keep at most 2 visible actions.
4. **A two-step add-site modal**: first "where from" (New / Folder / Backup), then a compact form with **Advanced collapsed** (`studio-07`, `studio-08`, `studio-09`).
5. **A scoped settings modal** with App | Service tabs, search, and a left nav (`studio-04`, `studio-11`). Use the **row pattern**: label + one-line description at left, control at right.
6. **Corner toasts with an inline remedy** ("Close and retry", `studio-02`), for errors *and* for long jobs' completion.
7. **The busy state in place**: the spinner replaces the play icon in the row and the header (`studio-15`). Nothing reflows.
8. **A collapsible sidebar** (`studio-16`), which matters at 1000 px.
9. **Keyboard hints** on the main actions (`on_key`), e.g. `S` start/stop, `O` open, `N` new site.

## Drop or fix

1. **Duplicate service UIs** (Dashboard cards and Stack tabs). Keep one service view.
2. **Stretching to 1920 px.** Cap reading content at about 1120–1200 px, or split wide screens into list + detail.
3. **The job bar's layout shift** (`wsv-11`). Show progress in place, plus a fixed status strip or toast.
4. **Disabled buttons as clutter.** Show Start *or* Stop and put Restart in the menu. Hide Start/Stop/Logs for a service that isn't installed.
5. **Accent overuse.** One violet primary per view. Other actions are ghost/outline. The faded-violet disabled state goes.
6. **Uppercase tracked section labels** ("MENU", "SERVICES"…). Use sentence-case group titles in `TEXT_MUTED`. Drop the "MENU" label entirely.
7. **The hero card** that repeats the sidebar's "n/m running". Merge the stack summary into one status strip.
8. **No success feedback** (`wsv-20`). Add a quiet toast for jobs over about 1 s.
9. **Six equal buttons per site row with Delete inline** (`wsv-23`). Keep Open plus a status glyph and move the rest to the site menu.
10. **Inline expansions** (Details, PHP) that push the list (`wsv-24`, `wsv-25`). Show them in a detail pane or popover instead.
11. **The empty Sites state** (`wsv-02`). Add a primary "New site" and one line on what a site gets.

## Bugs noticed along the way (not design)

- **The sandbox HTTPS create hung.** `wsv site create "Design Blog" -y --https` (release build, sandbox env) printed nothing and stayed idle for over 5 minutes, with no child process or window. A plain create of the same name was also very slow while its WordPress download crawled. This could be a slow-network artifact, but it's worth a timeout plus a progress line for the WordPress download, and a check of the CA trust step.
- **Port 80 conflicts with Studio.** WSV's Nginx and Studio's proxy both want :80 (`studio-02`, caused by the sandbox Nginx). WSV could detect Studio's proxy and name it in its own port-in-use error.

## Proposals and the decision

Three directions, as artifacts (sources in `mockups/`, sharing `mockups/ink.css`):

- **A, Control room** (sidebar of services and sites, Overview, per-site page with a ⋯ menu, toasts; NSH risk medium): https://claude.ai/artifact/NGfDo2D9aZsBKo5VZbBLAx, `mockups/direction-a.html`
- **B, Rail and master–detail** (icon rail, global status strip with job progress, Dashboard and Stack merged; risk low): https://claude.ai/artifact/JA2cjLRAEdhjFftiQEzEJj, `mockups/direction-b.html`
- **C, Sites first** (sites sidebar, service chips with popovers, stack in a sheet; risk higher): https://claude.ai/artifact/Kt8tCcxqGasDVP9tsUGkR5, `mockups/direction-c.html`

**The user chose A** (2026-12-21). The implementation spec was in `ai-docs/prompts/AGENT_PROMPT.md` (git history, before the `.agents` move); screenshots are kept locally in `.agents/screenshots/`.
