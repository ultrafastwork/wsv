//! The window's layout, "control room": a sidebar of the things wsv
//! manages (the Overview, a row per service, a row per site; Logs and
//! Settings at its foot), and the selected one beside it under a context
//! header (its name and state at the left, its one primary action at the
//! right). Results arrive as toasts at the bottom right; a running job shows
//! in the header and on its own row, so nothing moves.
//!
//! The title bar is the app's own (hidden system bar): the header is the
//! drag area, the system's caption buttons drawn over its right end.

use crate::backend::Action;
use crate::model::{self, Svc, listed_tally, site_state};
use crate::pages;
use crate::store::{Notice, Page, Store, Subject, Tone, UpdateState, store};
use crate::ui::theme::{self as colors, size};
use crate::ui::{
    Variant, btn_sm, bubble, group_label, icon, icon_btn_sized, icons, mono, monogram, muted,
    ring_dot, row_label, row_meta, sidebar_row, site_mark, spinner,
};
use nsh_core::desktop::Shortcut;
use nsh_core::element::AdaptiveColor;
use nsh_core::element::StyleRefinement;
use nsh_core::element::desktop::title_bar;
use nsh_core::prelude::*;
use wsv_core::ServiceKind;
use wsv_core::service::State;

/// How the window's width lays the app out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    /// 1200 points and wider: two columns, the full sidebar.
    Wide,
    /// Narrower: one column, a narrower sidebar without versions.
    Narrow,
    /// Under 900: the sidebar shows dots, tiles and icons only.
    Rail,
}

/// The window's layout, kept by the shell so that views change when the
/// layout does, not on every point of a resize.
#[derive(Clone, Copy)]
struct Layout(Memo<Mode>);

/// The layout for the window's width now (reactive).
pub(crate) fn mode() -> Mode {
    match use_context::<Layout>() {
        Some(Layout(memo)) => memo.get(),
        None => width_mode(),
    }
}

fn width_mode() -> Mode {
    let width = nsh_core::element::window().width.0;
    if width >= size::WIDE {
        Mode::Wide
    } else if width >= size::RAIL {
        Mode::Narrow
    } else {
        Mode::Rail
    }
}

pub(crate) fn wide() -> bool {
    mode() == Mode::Wide
}

pub fn shell() -> impl IntoElement {
    let store = store();
    provide_context(Layout(computed(width_mode)));
    shortcuts(store);
    view()
        .flex_1()
        .flex_row()
        .bg(colors::BG)
        .text_color(colors::TEXT)
        .child(sidebar(store))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .relative()
                // One screen at a time; each one's timers and tasks end
                // when another is chosen.
                .child(dynamic(move || match store.page.get() {
                    Page::Overview => pages::overview().into_element(),
                    Page::Service(kind) => pages::service(kind).into_element(),
                    Page::Site(name) => pages::site(name).into_element(),
                    Page::NewSite => pages::new_site().into_element(),
                    Page::Logs => pages::logs().into_element(),
                    Page::Settings => pages::settings().into_element(),
                }))
                .child(toasts(store)),
        )
}

/// The app's keys: `Ctrl+1` Overview, `Ctrl+N` new site, `Ctrl+,`
/// Settings, `Ctrl+O` / `Ctrl+Shift+O` open the selected site / its admin.
fn shortcuts(store: Store) {
    let bind = |keys: &str, f: Box<dyn Fn()>| {
        // A keystroke the platform refuses would end the shell: check first.
        if Shortcut::parse(keys, false).is_ok() {
            on_key(keys, move |_| f());
        }
    };
    bind("mod+1", Box::new(move || store.open(Page::Overview)));
    bind("mod+n", Box::new(move || store.open(Page::NewSite)));
    bind("mod+,", Box::new(move || store.open(Page::Settings)));
    bind(
        "mod+o",
        Box::new(move || {
            if let Some(site) = selected_site(store) {
                store.open_link(site.url);
            }
        }),
    );
    bind(
        "shift+mod+o",
        Box::new(move || {
            if let Some(site) = selected_site(store)
                && site.kind == wsv_core::site::SiteKind::WordPress.label()
            {
                store.open_link(admin_url(&site.url));
            }
        }),
    );
}

fn selected_site(store: Store) -> Option<model::Site> {
    match untracked(|| store.page.get()) {
        Page::Site(name) => untracked(|| store.site(&name)),
        _ => None,
    }
}

/// A WordPress site's admin.
pub(crate) fn admin_url(url: &str) -> String {
    format!("{}/wp-admin/", url.trim_end_matches('/'))
}

// --- The sidebar ---------------------------------------------------------

fn sidebar(store: Store) -> impl IntoElement {
    view()
        .w(move || {
            px(match mode() {
                Mode::Wide => size::SIDEBAR,
                Mode::Narrow => size::SIDEBAR_MID,
                Mode::Rail => size::SIDEBAR_RAIL,
            })
        })
        .flex_shrink_0()
        .px(px(size::SIDEBAR_PAD_X))
        .pb(px(size::SIDEBAR_PAD_BOTTOM))
        .bg(colors::SIDEBAR)
        .border_r_1()
        .border_color(colors::BORDER)
        .child(brand())
        .child(
            scroll().flex_1().child(
                view()
                    .pb_2()
                    .child(overview_row(store))
                    .child(stack_group(store))
                    .child(sites_group(store)),
            ),
        )
        .child(footer(store))
}

/// `assets/wsv-mark.png` (178 × 108 px), as a `data:` URI the build script
/// wrote; drawn at 18 pt wide, so it stays sharp up to 400 % scaling.
const LOGO: &str = include_str!(concat!(env!("OUT_DIR"), "/wsv-mark.uri"));
const LOGO_TILE: f32 = 30.0;
const LOGO_WIDTH: f32 = 18.0;
const LOGO_HEIGHT: f32 = LOGO_WIDTH * 108.0 / 178.0;

/// The app's mark (the gradient W, the only gradient), in the title bar's
/// band: it moves the window too.
fn brand() -> impl IntoElement {
    view()
        .window_drag(true)
        .h(px(size::BRAND_HEIGHT))
        .flex_shrink_0()
        .px(px(6.0))
        .flex_row()
        .items_center()
        .justify_start()
        .style_when(move || mode() == Mode::Rail, |s| s.justify_center().px_0())
        .gap(px(10.0))
        .child(
            view()
                .accessibility_elements_hidden(true)
                .size(px(LOGO_TILE))
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .rounded(px(7.0))
                .bg(colors::RAISED)
                .border_1()
                .border_color(colors::BORDER_STRONG)
                .child(
                    image(LOGO)
                        .w(px(LOGO_WIDTH))
                        .h(px(LOGO_HEIGHT))
                        .flex_shrink_0(),
                ),
        )
        .child(when(
            move || mode() != Mode::Rail,
            || {
                text("wsv")
                    .text_size(px(14.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colors::TEXT)
            },
        ))
}

/// Rows center their mark and drop their text on the rail.
fn railed(row: nsh_base::ButtonElement) -> nsh_base::ButtonElement {
    row.style_when(move || mode() == Mode::Rail, |s| s.justify_center().px_0())
}

fn text_unless_rail(label: impl IntoElement + Clone + 'static) -> impl IntoElement {
    when(move || mode() != Mode::Rail, move || label.clone())
}

fn overview_row(store: Store) -> impl IntoElement {
    let on = move || store.page.with(|p| *p == Page::Overview);
    railed(sidebar_row(on))
        .test_id("side-overview")
        .accessibility_label("Overview")
        .on_press(move || store.open(Page::Overview))
        .child(icon(icons::GRID, 15.0, move || {
            if on() {
                colors::ACCENT_TEXT
            } else {
                colors::TEXT_MUTED
            }
        }))
        .child(text_unless_rail(row_label("Overview", on)))
}

/// A group's label, or a hairline on the rail.
fn group<E: IntoElement>(label: &'static str, extra: impl Fn() -> E + 'static) -> impl IntoElement {
    let rail = computed(|| mode() == Mode::Rail);
    dynamic(move || {
        if rail.get() {
            view()
                .h(px(1.0))
                .mx(px(10.0))
                .my(px(12.0))
                .bg(colors::BORDER)
                .into_element()
        } else {
            group_label(label, extra()).into_element()
        }
    })
}

fn stack_group(store: Store) -> impl IntoElement {
    let counts = computed(move || store.services.with(|l: &Vec<Svc>| listed_tally(l)));
    view()
        .child(group("STACK", move || {
            text(move || {
                let (r, t) = counts.get();
                if t == 0 {
                    String::new()
                } else {
                    format!("{r} of {t}")
                }
            })
            .text_size(px(size::GROUP_TEXT))
            .text_color(colors::TEXT_FAINT)
        }))
        .children(ServiceKind::ALL.map(|kind| {
            when(
                move || store.services.with(|l| l.iter().any(|s| s.kind == kind)),
                move || service_row(store, kind),
            )
        }))
}

/// What a service's row shows, compared so a poll that changes nothing
/// (the up time aside) redraws nothing.
#[derive(Debug, Clone, PartialEq)]
struct RowState {
    state: State,
    installed: bool,
    version: Option<String>,
    yields: bool,
    issues: bool,
}

fn row_state(store: Store, kind: ServiceKind) -> Memo<Option<RowState>> {
    computed(move || {
        store.services.with(|list| {
            let s = list.iter().find(|s| s.kind == kind)?;
            Some(RowState {
                state: s.state,
                installed: s.installed,
                version: s.version.clone(),
                yields: model::yields(s, list),
                issues: !s.issues.is_empty(),
            })
        })
    })
}

/// A service's state as a color.
pub(crate) fn service_tone(state: State, installed: bool, issues: bool) -> AdaptiveColor {
    match (installed, state) {
        (_, State::Running) => colors::OK,
        (_, State::Degraded) => colors::WARN,
        (true, State::Stopped) if issues => colors::WARN,
        _ => colors::IDLE,
    }
}

/// A service's dot: a ring while it isn't installed.
pub(crate) fn service_dot(row: Option<(State, bool, bool)>) -> AnyElement {
    match row {
        Some((_, false, _)) | None => ring_dot(colors::IDLE).into_element(),
        Some((state, true, issues)) => {
            crate::ui::dot(service_tone(state, true, issues)).into_element()
        }
    }
}

fn service_row(store: Store, kind: ServiceKind) -> impl IntoElement {
    let row = row_state(store, kind);
    let on = move || store.page.with(|p| *p == Page::Service(kind));
    let hovered = signal(false);
    let busy = move || store.busy_on(&Subject::Service(kind)) || store.busy_on(&Subject::All);
    // The actions take the version's place under the pointer, and on the
    // open service's row.
    let acting = move || {
        (hovered.get() || on())
            && mode() != Mode::Rail
            && row.with(|r| r.as_ref().is_some_and(|r| r.installed))
    };
    let id = kind.id();
    view()
        .relative()
        .on_mouse_enter(move |_: &MouseEvent| hovered.set(true))
        .on_mouse_leave(move |_: &MouseEvent| hovered.set(false))
        .child(
            railed(sidebar_row(on))
                .test_id(&format!("side-svc-{id}"))
                .accessibility_label(kind.display_name())
                .on_press(move || store.open(Page::Service(kind)))
                .child(view().w(px(10.0)).items_center().child(dynamic(move || {
                    service_dot(row.with(|r| r.as_ref().map(|r| (r.state, r.installed, r.issues))))
                })))
                .child(text_unless_rail(row_label(kind.stack_name(), on)))
                .child(when(
                    move || mode() == Mode::Wide && !acting() && !busy(),
                    move || {
                        row_meta(move || {
                            row.with(|r| match r {
                                None => String::new(),
                                Some(r) if !r.installed => "not installed".into(),
                                Some(r) if r.yields => "yields".into(),
                                Some(r) => r.version.clone().unwrap_or_default(),
                            })
                        })
                    },
                ))
                .child(when(
                    move || busy() && mode() != Mode::Rail,
                    || spinner(12.0, colors::ACCENT_TEXT),
                )),
        )
        .child(when(
            move || acting() && !busy(),
            move || {
                view()
                    .absolute()
                    .top(px(6.0))
                    .right(px(6.0))
                    .flex_row()
                    .gap(px(2.0))
                    .child(dynamic(move || {
                        let running =
                            row.with(|r| r.as_ref().is_some_and(|r| r.state != State::Stopped));
                        row_actions(store, kind, running).into_element()
                    }))
            },
        ))
}

/// Restart and Stop, or Start: icon buttons on a service's row.
fn row_actions(store: Store, kind: ServiceKind, running: bool) -> View {
    let id = kind.id();
    let small = |glyph, label: &'static str, tid: String, action: Action| {
        icon_btn_sized(glyph, label, 22.0, move |b| {
            b.test_id(&tid)
                .disabled(move || store.busy())
                .on_press(move || store.act(kind, action))
        })
    };
    let row = view().flex_row().gap(px(2.0));
    if running {
        row.child(small(
            icons::REFRESH,
            "Restart",
            format!("side-restart-{id}"),
            Action::Restart,
        ))
        .child(small(
            icons::STOP,
            "Stop",
            format!("side-stop-{id}"),
            Action::Stop,
        ))
    } else {
        row.child(small(
            icons::PLAY,
            "Start",
            format!("side-start-{id}"),
            Action::Start,
        ))
    }
}

fn sites_group(store: Store) -> impl IntoElement {
    view()
        .child(group("SITES", move || {
            icon_btn_sized(icons::ADD, "New site", 20.0, move |b| {
                b.test_id("side-new-site")
                    .on_press(move || store.open(Page::NewSite))
            })
        }))
        // On the rail the group has no label, so no +: a row of its own.
        .child(when(
            move || mode() == Mode::Rail,
            move || {
                railed(sidebar_row(move || {
                    store.page.with(|p| *p == Page::NewSite)
                }))
                .test_id("side-new-site-rail")
                .accessibility_label("New site")
                .on_press(move || store.open(Page::NewSite))
                .child(icon(icons::ADD, 14.0, colors::TEXT_MUTED))
            },
        ))
        .child(dynamic(move || {
            let names: Vec<String> = store
                .sites
                .with(|s| s.list.iter().map(|s| s.name.clone()).collect());
            if names.is_empty() {
                return when(
                    move || mode() != Mode::Rail && store.sites.with(|s| s.loaded),
                    || {
                        text("No sites yet")
                            .px(px(size::ROW_PAD_X))
                            .py_1()
                            .text_size(px(13.0))
                            .text_color(colors::TEXT_FAINT)
                    },
                )
                .into_element();
            }
            view()
                .children(names.into_iter().map(|name| site_row(store, name)))
                .into_element()
        }))
}

/// A site's state as a color.
pub(crate) fn site_tone(state: &model::SiteState) -> AdaptiveColor {
    match state {
        model::SiteState::Serving => colors::OK,
        s if s.is_warning() => colors::WARN,
        _ => colors::IDLE,
    }
}

fn site_row(store: Store, name: String) -> impl IntoElement {
    let on = {
        let name = name.clone();
        computed(move || {
            store
                .page
                .with(|p| matches!(p, Page::Site(n) if *n == name))
        })
    };
    let on = move || on.get();
    let tone = {
        let name = name.clone();
        computed(move || {
            let site = store.site(&name);
            store
                .services
                .with(|list| site.map_or(colors::IDLE, |s| site_tone(&site_state(&s, list))))
        })
    };
    let busy = {
        let name = name.clone();
        move || store.busy_on(&Subject::Site(name.clone()))
    };
    let open = name.clone();
    railed(sidebar_row(on))
        .test_id(&format!("side-site-{name}"))
        .accessibility_label(name.clone())
        .on_press(move || store.open(Page::Site(open.clone())))
        .child(monogram(site_mark(&name), size::ROW_TILE))
        .child(text_unless_rail(row_label(name.clone(), on)))
        .child(when(
            move || mode() != Mode::Rail,
            move || {
                let busy = busy.clone();
                dynamic(move || {
                    if busy() {
                        spinner(12.0, colors::ACCENT_TEXT).into_element()
                    } else {
                        view()
                            .size(px(8.0))
                            .rounded_full()
                            .bg(move || tone.get())
                            .into_element()
                    }
                })
            },
        ))
}

fn footer(store: Store) -> impl IntoElement {
    let logs = computed(move || store.page.with(|p| *p == Page::Logs));
    let settings = computed(move || store.page.with(|p| *p == Page::Settings));
    let (logs, settings) = (move || logs.get(), move || settings.get());
    view()
        .flex_shrink_0()
        .pt(px(10.0))
        .border_t_1()
        .border_color(colors::BORDER)
        // A newer wsv, above the rows, so it stands out without taking the
        // page's primary color.
        .child(update_button(store))
        .child(
            railed(sidebar_row(logs))
                .test_id("side-logs")
                .accessibility_label("Logs")
                .on_press(move || store.open(Page::Logs))
                .child(icon(icons::DOCUMENT, 15.0, move || ink(logs())))
                .child(text_unless_rail(row_label("Logs", logs))),
        )
        .child(
            railed(sidebar_row(settings))
                .test_id("side-settings")
                .accessibility_label("Settings")
                .on_press(move || store.open(Page::Settings))
                .child(icon(icons::SETTINGS, 15.0, move || ink(settings())))
                .child(text_unless_rail(row_label("Settings", settings)))
                .child(when(
                    move || mode() == Mode::Wide,
                    || row_meta(wsv_core::VERSION),
                )),
        )
}

/// A newer wsv: one press installs it and restarts the app, with its
/// progress on the button. A copy that can't replace itself (`cargo
/// install`) gets a button to Settings, which says why. Only its glyph and a
/// dot stay on the rail.
fn update_button(store: Store) -> impl IntoElement {
    let installable = signal(false);
    let backend = store.backend();
    spawn(async move {
        if let Ok(r) = blocking(move || backend.can_update()).await {
            installable.set(r.is_ok());
        }
    });
    let offer = computed(move || match store.update.get() {
        UpdateState::Available(o) => Some(o),
        _ => None,
    });
    let version = move || offer.with(|o| o.as_ref().map(|o| o.version.clone()).unwrap_or_default());
    let updating = computed(move || store.busy_on(&Subject::Wsv));
    let fraction = move || store.job.with(|j| j.as_ref().and_then(|j| j.fraction));
    let label = move || {
        if updating.get() {
            match fraction() {
                Some(f) => format!("Downloading {:.0}%", f * 100.0),
                None => "Updating…".to_owned(),
            }
        } else if installable.get() {
            "Update & restart".to_owned()
        } else {
            "Update available".to_owned()
        }
    };
    let tip = move || {
        if installable.get() {
            format!("Install wsv {} and restart the app", version())
        } else {
            format!("wsv {}: see Settings", version())
        }
    };
    when(
        move || offer.with(Option::is_some) || updating.get(),
        move || {
            view()
                .mb(px(6.0))
                .tooltip(bubble(tip).into_element())
                .child(
                    nsh_base::button()
                        .test_id("update-available")
                        .accessibility_label(move || Some(SharedString::from(label())))
                        .relative()
                        .overflow_hidden()
                        .h(px(size::ROW_HEIGHT))
                        .px(px(size::ROW_PAD_X - 1.0))
                        .flex_row()
                        .items_center()
                        .gap(px(size::ROW_GAP))
                        .rounded(px(size::BUTTON_RADIUS))
                        .bg(colors::CONTROL)
                        .border_1()
                        .border_color(colors::BORDER_STRONG)
                        .transition()
                        .hover(|s| {
                            s.bg(colors::CONTROL_HOVER)
                                .border_color(colors::BORDER_HOVER)
                        })
                        .focus_visible(|s| s.outline(px(2.0)).outline_color(colors::RING))
                        .active(|s| s.opacity(0.75))
                        .style_when(move || mode() == Mode::Rail, |s| s.justify_center().px_0())
                        // Another job runs: the update waits for it.
                        .disabled(move || store.busy())
                        .on_press(move || match untracked(|| offer.get()) {
                            Some(o) if untracked(|| installable.get()) => store.install_update(o),
                            _ => store.open(Page::Settings),
                        })
                        .child(dynamic(move || {
                            if updating.get() {
                                spinner(13.0, colors::ACCENT_TEXT).into_element()
                            } else {
                                icon(icons::DOWNLOAD, 14.0, colors::ACCENT_TEXT).into_element()
                            }
                        }))
                        .child(when(
                            move || mode() != Mode::Rail,
                            move || {
                                text(label)
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .number_of_lines(1)
                                    .text_size(px(size::BUTTON_TEXT))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(colors::ACCENT_TEXT)
                            },
                        ))
                        .child(when(
                            move || mode() != Mode::Rail && !updating.get(),
                            move || row_meta(version),
                        ))
                        .child(when(
                            move || mode() == Mode::Rail && !updating.get(),
                            || {
                                view()
                                    .absolute()
                                    .top(px(5.0))
                                    .right(px(7.0))
                                    .size(px(6.0))
                                    .rounded_full()
                                    .bg(colors::ACCENT_TEXT)
                            },
                        ))
                        // The download, along the button's bottom edge.
                        .child(when(
                            move || updating.get() && fraction().is_some(),
                            move || {
                                view()
                                    .absolute()
                                    .left(px(0.0))
                                    .bottom(px(0.0))
                                    .h(px(2.0))
                                    .w(move || relative(fraction().unwrap_or(0.0).clamp(0.0, 1.0)))
                                    .bg(colors::ACCENT_LINE)
                            },
                        )),
                )
        },
    )
}

fn ink(on: bool) -> AdaptiveColor {
    if on {
        colors::ACCENT_TEXT
    } else {
        colors::TEXT_MUTED
    }
}

// --- The content ---------------------------------------------------------

/// A page: its context header over its body, which scrolls.
pub(crate) fn page(header: impl IntoElement, body: impl IntoElement) -> View {
    view().flex_1().min_h(px(0.0)).child(header).child(body)
}

/// A page's title in its header.
pub(crate) fn title(content: impl IntoReactive<SharedString>) -> Text {
    text(content)
        .flex_shrink_0()
        .number_of_lines(1)
        .text_size(px(size::HEADER_TITLE))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(colors::TEXT)
}

/// The context header: the object's name and state at the left, its
/// actions at the right (one primary), what the job running does between
/// them and a progress hairline along its bottom edge. It is the window's
/// drag area; its right end is kept free for the caption buttons.
pub(crate) fn header(left: impl IntoElement, right: impl IntoElement) -> View {
    let store = store();
    view()
        .test_id("header")
        .h(px(size::HEADER_HEIGHT))
        .flex_shrink_0()
        .relative()
        .window_drag(true)
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .pl(px(size::HEADER_PAD_X))
        .pr(move || {
            let bar = title_bar();
            px(if bar.top.0 > 0.0 {
                bar.right.0.max(size::CAPTION_ROOM) + size::CAPTION_GAP
            } else {
                size::HEADER_PAD_X
            })
        })
        .border_b_1()
        .border_color(colors::BORDER)
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .min_w(px(0.0))
                .flex_shrink(1.0)
                .child(left),
        )
        .child(view().flex_1().min_w(px(8.0)))
        .child(job_line(store))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .flex_shrink_0()
                .child(right),
        )
        .child(job_hairline(store))
}

/// "Installing PHP 8.5.1 · 62%": the job running, in the header.
fn job_line(store: Store) -> impl IntoElement {
    when(
        move || store.job.with(Option::is_some),
        move || {
            let job = store.job;
            view()
                .test_id("job")
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .min_w(px(0.0))
                .flex_shrink(1.0)
                .max_w(px(360.0))
                .child(spinner(12.0, colors::ACCENT_TEXT))
                .child(
                    text(move || {
                        job.with(|j| {
                            j.as_ref().map_or_else(String::new, |j| {
                                let mut line = j.title.clone();
                                if !j.step.is_empty() && j.step != j.title {
                                    line.push_str(&format!(" · {}", j.step));
                                }
                                if let Some(f) = j.fraction {
                                    line.push_str(&format!(" · {:.0}%", f * 100.0));
                                }
                                line
                            })
                        })
                    })
                    .number_of_lines(1)
                    .min_w(px(0.0))
                    .text_size(px(12.0))
                    .text_color(colors::TEXT_MUTED),
                )
        },
    )
}

/// A 2-point line along the header's bottom edge: the job's progress (a
/// pulse while it can't be told).
fn job_hairline(store: Store) -> impl IntoElement {
    when(
        move || store.job.with(Option::is_some),
        move || {
            let fraction = move || store.job.with(|j| j.as_ref().and_then(|j| j.fraction));
            view()
                .absolute()
                .left(px(0.0))
                .right(px(0.0))
                .bottom(px(-1.0))
                .h(px(2.0))
                .child(dynamic(move || match fraction() {
                    Some(_) => view()
                        .h_full()
                        .w(move || relative(fraction().unwrap_or(0.0).clamp(0.0, 1.0)))
                        .bg(colors::ACCENT_LINE)
                        .into_element(),
                    None => view()
                        .h_full()
                        .w(relative(1.0))
                        .bg(colors::ACCENT_LINE)
                        .animate_pulse()
                        .into_element(),
                }))
        },
    )
}

/// A page's scrolling body: padded, its content centered up to `max` wide.
pub(crate) fn body(max: f32, content: impl IntoElement) -> impl IntoElement {
    scroll().flex_1().child(
        view()
            .py(move || {
                px(if wide() {
                    size::BODY_PAD.0
                } else {
                    size::BODY_PAD_NARROW.0
                })
            })
            .px(move || {
                px(if wide() {
                    size::BODY_PAD.1
                } else {
                    size::BODY_PAD_NARROW.1
                })
            })
            .items_center()
            .child(
                view()
                    .w(relative(1.0))
                    .max_w(px(max))
                    .gap(px(size::COL_GAP))
                    .child(content),
            ),
    )
}

/// Two columns of `tracks` on a wide window, one under 1200 points.
pub(crate) fn columns(
    tracks: &'static str,
    left: impl IntoElement,
    right: impl IntoElement,
) -> View {
    view()
        .grid()
        .grid_template_columns(move || {
            SharedString::from(if wide() { tracks } else { "minmax(0, 1fr)" })
        })
        .items_start()
        .gap(px(size::COL_GAP))
        .child(left)
        .child(right)
}

/// A column of cards.
pub(crate) fn stack() -> View {
    view().min_w(px(0.0)).gap(px(size::COL_GAP))
}

// --- Menus ---------------------------------------------------------------

/// A menu's popup: opaque, a hairline, no shadow.
pub(crate) fn menu_style(s: StyleRefinement) -> StyleRefinement {
    s.w(px(size::MENU_WIDTH))
        .p(px(size::MENU_PAD))
        .rounded(px(size::CARD_RADIUS))
        .bg(colors::CONTROL)
        .border_1()
        .border_color(colors::BORDER_HOVER)
}

/// One item of a menu: its label, its keys at the end; `danger` in `BAD`.
pub(crate) fn menu_entry(
    id: impl Into<String>,
    label: &'static str,
    keys: Option<&'static str>,
    danger: bool,
    on_select: impl Fn() + 'static,
) -> impl IntoElement {
    let ink = if danger { colors::BAD } else { colors::TEXT };
    nsh_base::menu_item()
        .accessibility_label(label)
        .destructive(danger)
        .on_select(on_select)
        .child(
            view()
                .test_id(&id.into())
                .h(px(size::MENU_ITEM_HEIGHT))
                .px(px(9.0))
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .rounded(px(5.0))
                .hover(|s| s.bg(colors::CONTROL_HOVER))
                .child(text(label).flex_1().text_size(px(13.0)).text_color(ink))
                .children(keys.map(crate::ui::kbd)),
        )
}

/// A hairline between groups of a menu's items.
pub(crate) fn menu_line() -> impl IntoElement {
    // A rule across the menu (nsh_base's separator draws none here).
    view()
        .focusable(false)
        .self_stretch()
        .h(px(1.0))
        .my(px(5.0))
        .bg(colors::BORDER)
}

// --- Toasts --------------------------------------------------------------

fn toasts(store: Store) -> impl IntoElement {
    view()
        .absolute()
        .right(px(size::TOAST_INSET))
        .bottom(px(size::TOAST_INSET))
        .items_end()
        .gap(px(8.0))
        .child(each(
            store.notices,
            |n: &Notice| n.id,
            move |n, _| toast(store, n.get_untracked()),
        ))
}

fn tone_of(tone: Tone) -> (AdaptiveColor, char) {
    match tone {
        Tone::Success => (colors::OK, icons::CHECK),
        Tone::Warning => (colors::WARN, icons::WARNING),
        Tone::Error => (colors::BAD, icons::ERROR),
    }
}

/// Notes shown under a toast's message; more are in Activity and the logs.
const TOAST_NOTES: usize = 4;

/// One result: opaque, a hairline (`BAD`'s for an error), no shadow.
fn toast(store: Store, n: Notice) -> impl IntoElement {
    let id = n.id;
    let (tone, glyph) = tone_of(n.tone);
    let width = if n.hint.is_some() || n.password.is_some() {
        size::TOAST_WIDTH_FIX
    } else {
        size::TOAST_WIDTH
    };
    let extra = n.notes.len().saturating_sub(TOAST_NOTES);
    view().test_id(&format!("toast-{id}")).child(
        view()
            .test_id(&format!("notice-{id}"))
            .w(px(width))
            .flex_row()
            .items_start()
            .gap(px(10.0))
            .py(px(size::TOAST_PAD.0))
            .px(px(size::TOAST_PAD.1))
            .rounded(px(size::CARD_RADIUS))
            .bg(colors::SURFACE)
            .border_1()
            .border_color(if n.tone == Tone::Error {
                colors::BAD.opacity(0.45)
            } else {
                colors::BORDER_HOVER
            })
            .child(icon(glyph, 14.0, tone).pt(px(2.0)))
            .child(
                view()
                    .flex_1()
                    .min_w(px(0.0))
                    .gap(px(4.0))
                    .child(
                        text(n.message.clone())
                            .text_size(px(14.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(colors::TEXT),
                    )
                    .children(
                        n.notes
                            .iter()
                            .take(TOAST_NOTES)
                            .map(|line| muted(line.clone())),
                    )
                    .children((extra > 0).then(|| muted(format!("+{extra} more in Activity"))))
                    .children(n.password.clone().map(|p| password_well(store, p)))
                    .children(n.hint.clone().map(|h| fix_well(store, h)))
                    .children((!n.remedies.is_empty()).then(|| {
                        view().flex_row().gap(px(6.0)).pt(px(4.0)).children(
                            n.remedies.iter().take(2).enumerate().map(|(i, &r)| {
                                let variant = if i == 0 {
                                    Variant::Secondary
                                } else {
                                    Variant::Ghost
                                };
                                btn_sm(r.label(), variant)
                                    .test_id(&format!("toast-{id}-{}", r.id()))
                                    .on_press(move || store.remedy(id, r))
                            }),
                        )
                    })),
            )
            .child(icon_btn_sized(icons::CLOSE, "Dismiss", 22.0, move |b| {
                b.test_id(&format!("dismiss-{id}"))
                    .on_press(move || store.dismiss(id))
            })),
    )
}

/// An error's `fix:` command, in a mono well with a copy button.
fn fix_well(store: Store, hint: String) -> impl IntoElement {
    copy_well(store, format!("fix: {hint}"), hint, "The command")
}

/// A generated password, shown only here, with a copy button.
fn password_well(store: Store, password: String) -> impl IntoElement {
    view()
        .gap(px(4.0))
        .child(muted("Admin password. Save it: it isn't shown again."))
        .child(copy_well(store, password.clone(), password, "The password").test_id("new-password"))
}

/// `shown` in a mono well, with a button that copies `copied` (`what`).
fn copy_well(store: Store, shown: String, copied: String, what: &'static str) -> View {
    view()
        .mt(px(4.0))
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .py(px(6.0))
        .pl(px(10.0))
        .pr(px(4.0))
        .rounded(px(size::BUTTON_RADIUS))
        .bg(colors::WELL)
        .border_1()
        .border_color(colors::BORDER)
        .child(mono(shown).flex_1().min_w(px(0.0)).text_color(colors::TEXT))
        .child(icon_btn_sized(icons::COPY, "Copy", 22.0, move |b| {
            b.on_press(move || store.copy(copied.clone(), what))
        }))
}
