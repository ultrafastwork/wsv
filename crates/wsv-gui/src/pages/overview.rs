//! The Overview: the stack and the sites at a glance. Its header has the
//! actions on all of it (test the Nginx configuration, start or stop all)
//! and the one primary, New site; the services as a table, the sites and
//! what happened lately beside them.

use crate::backend::Action;
use crate::model::{self, Svc, format_ports, format_uptime, listed_tally, site_state};
use crate::shell::{self, Mode, header, mode, page, service_dot, site_tone};
use crate::store::{Page, Store, Subject, Tone, store};
use crate::ui::theme::{self as colors, size};
use crate::ui::{
    Variant, btn, btn_sm, card_head, dot, ibtn, icon, icon_btn, icons, mono, monogram, muted,
    panel, pill, plain_pill, site_mark, spinner,
};
use nsh_base::menu;
use nsh_core::prelude::*;
use std::time::SystemTime;
use wsv_core::ServiceKind;
use wsv_core::supervisor::Level;

pub fn overview() -> impl IntoElement {
    let store = store();
    let none_installed = move || {
        store
            .services
            .with(|l| !l.is_empty() && l.iter().filter(|s| s.kind.is_core()).all(|s| !s.installed))
    };
    let body = shell::columns(
        size::OVERVIEW_COLUMNS,
        shell::stack().child(services_card(store)),
        shell::stack()
            .child(sites_card(store))
            .child(activity_card(store)),
    );
    page(
        header(
            view()
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .child(shell::title("Overview"))
                .child(dynamic(move || {
                    let (r, t) = store.services.with(|l: &Vec<Svc>| listed_tally(l));
                    if t == 0 {
                        return view().into_element();
                    }
                    let tone = if r == 0 { colors::IDLE } else { colors::OK };
                    pill(format!("{r} of {t} running"), tone)
                        .test_id("tally")
                        .into_element()
                })),
            header_actions(store, none_installed),
        ),
        shell::body(size::OVERVIEW_MAX, body),
    )
}

fn header_actions(store: Store, none_installed: impl Fn() -> bool + Copy + 'static) -> View {
    view()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .child(when(shell::wide, move || {
            ibtn(icons::HEALTH, "Test Nginx config", Variant::Ghost)
                .test_id("test-nginx")
                .on_press(move || test_config(store))
        }))
        .child(when(shell::wide, move || all_button(store)))
        .child(dynamic(move || {
            if none_installed() {
                btn("Install the stack", Variant::Primary)
                    .test_id("header-primary")
                    .disabled(move || store.busy())
                    .on_press(move || store.install_stack())
                    .into_element()
            } else {
                ibtn(icons::ADD, "New site", Variant::Primary)
                    .test_id("header-primary")
                    .on_press(move || store.open(Page::NewSite))
                    .into_element()
            }
        }))
        // Narrow: the rest in a menu.
        .child(when(
            move || !shell::wide(),
            move || {
                menu()
                    .trigger(more_trigger("overview-menu"))
                    .popup_style(shell::menu_style)
                    .child(shell::menu_entry(
                        "menu-test-nginx",
                        "Test Nginx config",
                        None,
                        false,
                        move || test_config(store),
                    ))
            },
        ))
}

/// The ⋯ button that opens a menu.
pub(super) fn more_trigger(id: &str) -> View {
    view()
        .test_id(id)
        .label("More")
        .size(px(size::BUTTON_HEIGHT))
        .items_center()
        .justify_center()
        .rounded(px(size::BUTTON_RADIUS))
        .border_1()
        .border_color(colors::BORDER_STRONG)
        .bg(colors::CONTROL)
        .hover(|s| {
            s.bg(colors::CONTROL_HOVER)
                .border_color(colors::BORDER_HOVER)
        })
        .child(icon(icons::MORE, 14.0, colors::TEXT_MUTED))
}

/// Stop all while something runs, Start all while nothing does.
fn all_button(store: Store) -> impl IntoElement {
    dynamic(move || {
        if store.any_running() {
            ibtn(icons::STOP, "Stop all", Variant::Secondary)
                .test_id("stop-all")
                .disabled(move || store.busy())
                .on_press(move || store.act_all(Action::Stop))
                .into_element()
        } else {
            ibtn(icons::PLAY, "Start all", Variant::Secondary)
                .test_id("start-all")
                .disabled(move || store.busy() || !store.any_to_start())
                .on_press(move || store.act_all(Action::Start))
                .into_element()
        }
    })
}

/// `nginx -t`: its result is a toast (and a line in Activity).
pub(crate) fn test_config(store: Store) {
    let backend = store.backend();
    spawn(async move {
        let result = blocking(move || backend.test_nginx()).await;
        let (tone, message, output) = match result {
            Ok(Ok(output)) => (Tone::Success, "Nginx configuration is valid", output),
            Ok(Err(e)) => (Tone::Error, "Nginx configuration has errors", e.message),
            Err(e) => (Tone::Error, "Nginx configuration has errors", e.to_string()),
        };
        store.log_activity(tone, message.to_owned());
        let notes = output
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_owned)
            .collect();
        store.notify(tone, message.to_owned(), notes, None);
    });
}

// --- Services --------------------------------------------------------------

fn table_columns() -> SharedString {
    if shell::wide() {
        "22px minmax(0, 1.3fr) minmax(0, 1fr) minmax(0, 0.8fr) minmax(0, 1fr) 150px".into()
    } else {
        "22px minmax(0, 1.3fr) minmax(0, 1fr) 150px".into()
    }
}

fn services_card(store: Store) -> impl IntoElement {
    let wide = shell::wide;
    panel()
        .test_id("services")
        .child(card_head(
            "Services",
            // Narrow: the actions on all of them move here from the header.
            when(move || !wide(), move || all_button(store)),
        ))
        .child(
            view()
                .grid()
                .grid_template_columns(table_columns)
                .items_center()
                .gap_3()
                .h(px(34.0))
                .px(px(size::CARD_ROW_PAD.1))
                .border_b_1()
                .border_color(colors::BORDER)
                .child(view())
                .child(col_label("Service"))
                .child(col_label("Version"))
                .child(when(wide, || col_label("Ports")))
                .child(when(wide, || col_label("Up")))
                .child(view()),
        )
        .children(ServiceKind::ALL.map(|kind| {
            when(
                move || store.services.with(|l| l.iter().any(|s| s.kind == kind)),
                move || service_row(store, kind),
            )
        }))
        .child(when(
            move || store.status_error.with(Option::is_some),
            move || {
                view().px(px(16.0)).py(px(12.0)).child(
                    text(move || {
                        format!(
                            "Status unavailable: {}",
                            store.status_error.get().unwrap_or_default()
                        )
                    })
                    .text_size(px(13.0))
                    .text_color(colors::BAD),
                )
            },
        ))
        .child(services_footer(store))
}

fn col_label(label: &'static str) -> Text {
    text(label)
        .text_size(px(12.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(colors::TEXT_FAINT)
}

fn service_row(store: Store, kind: ServiceKind) -> impl IntoElement {
    let svc = computed(move || store.service(kind));
    let id = kind.id();
    let busy = move || store.busy_on(&Subject::Service(kind)) || store.busy_on(&Subject::All);
    let field =
        move |f: fn(&Svc) -> String| move || svc.with(|s| s.as_ref().map(f).unwrap_or_default());
    // Not in use: not installed, or Redis giving way to Valkey.
    let idle_note = computed(move || {
        store.services.with(|l: &Vec<Svc>| {
            let s = l.iter().find(|s| s.kind == kind)?;
            if !s.installed {
                Some("not installed")
            } else if model::yields(s, l) {
                Some("Valkey is used")
            } else {
                None
            }
        })
    });
    view()
        .test_id(&format!("svc-row-{id}"))
        .border_b_1()
        .border_color(colors::BORDER)
        .child(
            view()
                .grid()
                .grid_template_columns(table_columns)
                .items_center()
                .gap_3()
                .min_h(px(48.0))
                .px(px(size::CARD_ROW_PAD.1))
                .hover(|s| s.bg(colors::SURFACE_HOVER))
                .child(dynamic(move || {
                    service_dot(svc.with(|s| {
                        s.as_ref()
                            .map(|s| (s.state, s.installed, !s.issues.is_empty()))
                    }))
                }))
                .child(
                    nsh_base::button()
                        .test_id(&format!("svc-name-{id}"))
                        .self_start()
                        .min_w(px(0.0))
                        .py(px(14.0))
                        .on_press(move || store.open(Page::Service(kind)))
                        .child(
                            text(kind.display_name())
                                .number_of_lines(1)
                                .text_size(px(14.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(move || {
                                    if idle_note.get().is_some() {
                                        colors::TEXT_MUTED
                                    } else {
                                        colors::TEXT
                                    }
                                })
                                .hover(|s| s.text_color(colors::ACCENT_TEXT)),
                        ),
                )
                .child(mono(field(|s| match &s.version {
                    Some(v) if s.installed => v.clone(),
                    _ => "—".into(),
                })))
                .child(when(shell::wide, move || {
                    mono(field(|s| {
                        if s.ports.is_empty() {
                            "—".into()
                        } else {
                            format_ports(&s.ports)
                        }
                    }))
                }))
                .child(when(shell::wide, move || {
                    dynamic(move || match idle_note.get() {
                        Some(note) => text(note)
                            .number_of_lines(1)
                            .text_size(px(13.0))
                            .text_color(colors::TEXT_FAINT)
                            .into_element(),
                        None => mono(field(|s| {
                            s.uptime_secs
                                .map(format_uptime)
                                .unwrap_or_else(|| "—".into())
                        }))
                        .into_element(),
                    })
                }))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .justify_end()
                        .gap(px(2.0))
                        .child(dynamic(move || {
                            if busy() {
                                return spinner(13.0, colors::ACCENT_TEXT).into_element();
                            }
                            let (installed, running, url) = svc.with(|s| {
                                s.as_ref().map_or((true, false, None), |s| {
                                    (s.installed, s.running(), s.url.clone())
                                })
                            });
                            row_actions(store, kind, installed, running, url).into_element()
                        })),
                ),
        )
        // What is wrong with it, under the row.
        .child(when(
            move || svc.with(|s| s.as_ref().is_some_and(|s| !s.issues.is_empty())),
            move || {
                view()
                    .px(px(16.0))
                    .pl(px(16.0 + 22.0 + 12.0))
                    .pb(px(12.0))
                    .gap(px(4.0))
                    .child(dynamic(move || {
                        let lines =
                            svc.with(|s| s.as_ref().map(|s| s.issues.clone()).unwrap_or_default());
                        view()
                            .gap(px(4.0))
                            .children(lines.into_iter().map(|line| {
                                text(line).text_size(px(12.5)).text_color(colors::WARN)
                            }))
                            .into_element()
                    }))
            },
        ))
}

fn row_actions(
    store: Store,
    kind: ServiceKind,
    installed: bool,
    running: bool,
    url: Option<String>,
) -> View {
    let id = kind.id();
    let row = view().flex_row().items_center().gap(px(2.0));
    if !installed {
        return row.child(
            btn_sm("Install", Variant::Secondary)
                .test_id(&format!("install-{id}"))
                .on_press(move || store.open(Page::Service(kind))),
        );
    }
    if !running {
        return row.child(
            btn_sm("Start", Variant::Secondary)
                .test_id(&format!("start-{id}"))
                .disabled(move || store.busy())
                .on_press(move || store.act(kind, Action::Start)),
        );
    }
    // Nginx serves http://127.0.0.1/; the others their own page (Mailpit).
    let url = url.or_else(|| (kind == ServiceKind::Nginx).then(|| "http://127.0.0.1/".into()));
    row.children(url.map(|url| {
        icon_btn(icons::OPEN, "Open", move |b| {
            b.test_id(&format!("open-{id}"))
                .on_press(move || store.open_link(url.clone()))
        })
    }))
    .child(icon_btn(icons::REFRESH, "Restart", move |b| {
        b.test_id(&format!("restart-{id}"))
            .disabled(move || store.busy())
            .on_press(move || store.act(kind, Action::Restart))
    }))
    .child(icon_btn(icons::STOP, "Stop", move |b| {
        b.test_id(&format!("stop-{id}"))
            .disabled(move || store.busy())
            .on_press(move || store.act(kind, Action::Stop))
    }))
}

/// The supervisor's state and where the sites live.
fn services_footer(store: Store) -> impl IntoElement {
    view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(10.0))
        .px(px(16.0))
        .py(px(12.0))
        .child(
            text("Supervisor")
                .text_size(px(13.0))
                .text_color(colors::TEXT_MUTED),
        )
        .child(dynamic(move || {
            let kept = store
                .supervisor
                .with(|s| s.as_ref().map(|i| i.kept().len()));
            match kept {
                Some(n) => pill(format!("keeping {n}"), colors::OK),
                None => pill("off", colors::IDLE),
            }
            .test_id("supervisor-state")
            .into_element()
        }))
        .child(view().flex_1())
        .child(
            mono(move || {
                let root = store.sites.with(|s| s.root.clone());
                if root.is_empty() {
                    String::new()
                } else {
                    format!("sites in {root}")
                }
            })
            .number_of_lines(1)
            .text_color(colors::TEXT_FAINT),
        )
}

// --- Sites -----------------------------------------------------------------

fn sites_card(store: Store) -> impl IntoElement {
    panel()
        .test_id("sites")
        .child(card_head(
            "Sites",
            text(move || {
                let n = store.sites.with(|s| s.list.len());
                if n == 0 { String::new() } else { n.to_string() }
            })
            .text_size(px(12.0))
            .text_color(colors::TEXT_FAINT),
        ))
        .child(dynamic(move || {
            let (loaded, names, error) = store.sites.with(|s| {
                (
                    s.loaded,
                    s.list.iter().map(|s| s.name.clone()).collect::<Vec<_>>(),
                    s.error.clone(),
                )
            });
            if let Some(e) = error {
                return view()
                    .p(px(16.0))
                    .child(text(e).text_size(px(13.0)).text_color(colors::BAD))
                    .into_element();
            }
            if !loaded {
                return view()
                    .p(px(16.0))
                    .child(muted("Reading the sites…"))
                    .into_element();
            }
            if names.is_empty() {
                return view()
                    .flex_row()
                    .items_center()
                    .gap(px(10.0))
                    .p(px(16.0))
                    .child(muted("No sites yet.").flex_1())
                    .child(
                        btn_sm("New site", Variant::Secondary)
                            .test_id("empty-new-site")
                            .on_press(move || store.open(Page::NewSite)),
                    )
                    .into_element();
            }
            view()
                .children(
                    names
                        .into_iter()
                        .enumerate()
                        .map(|(i, name)| site_line(store, name, i == 0)),
                )
                .into_element()
        }))
}

fn site_line(store: Store, name: String, first: bool) -> impl IntoElement {
    let site = {
        let name = name.clone();
        computed(move || store.site(&name))
    };
    let tone = computed(move || {
        site.with(|s| {
            s.as_ref().map_or(colors::IDLE, |s| {
                store.services.with(|l| site_tone(&site_state(s, l)))
            })
        })
    });
    let open = name.clone();
    let row = view()
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .pr(px(10.0))
        .hover(|s| s.bg(colors::SURFACE_HOVER));
    let row = if first {
        row
    } else {
        row.border_t_1().border_color(colors::BORDER)
    };
    row.child(
        nsh_base::button()
            .test_id(&format!("site-row-{name}"))
            .flex_1()
            .min_w(px(0.0))
            .flex_row()
            .items_center()
            .gap(px(12.0))
            .py(px(11.0))
            .pl(px(16.0))
            .on_press(move || store.open(Page::Site(open.clone())))
            .child(monogram(site_mark(&name), 28.0))
            .child(
                view()
                    .flex_1()
                    .min_w(px(0.0))
                    .gap(px(2.0))
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                text(name.clone())
                                    .number_of_lines(1)
                                    .text_size(px(14.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(colors::TEXT),
                            )
                            .child(view().size(px(7.0)).rounded_full().bg(move || tone.get())),
                    )
                    .child(
                        mono(move || {
                            site.with(|s| s.as_ref().map(|s| s.url.clone()).unwrap_or_default())
                        })
                        .number_of_lines(1)
                        .text_size(px(12.0)),
                    ),
            ),
    )
    .child(when(
        move || mode() == Mode::Wide,
        move || plain_pill(move || site.with(|s| s.as_ref().map_or("", |s| s.kind))),
    ))
    .child(icon_btn(icons::OPEN, "Open site", move |b| {
        b.test_id(&format!("open-site-{name}")).on_press(move || {
            if let Some(url) = site.with(|s| s.as_ref().map(|s| s.url.clone())) {
                store.open_link(url);
            }
        })
    }))
}

// --- Activity --------------------------------------------------------------

/// Lines the Activity card shows.
const ACTIVITY_SHOWN: usize = 8;

#[derive(Clone, PartialEq)]
struct Line {
    at: SystemTime,
    tone: Tone,
    message: String,
}

fn activity_card(store: Store) -> impl IntoElement {
    // The app's results and the supervisor's events, newest first.
    let lines = computed(move || {
        let mut all: Vec<Line> = store.activity.with(|a| {
            a.iter()
                .map(|a| Line {
                    at: a.at,
                    tone: a.tone,
                    message: a.message.clone(),
                })
                .collect()
        });
        store.supervisor.with(|s| {
            if let Some(info) = s {
                all.extend(info.events.iter().filter_map(|e| {
                    Some(Line {
                        at: wsv_core::fsutil::parse_utc(&e.at)?,
                        tone: match e.level {
                            Level::Info => Tone::Success,
                            Level::Warn => Tone::Warning,
                            Level::Error => Tone::Error,
                        },
                        message: format!("wsvd: {}", e.message),
                    })
                }));
            }
        });
        all.sort_by_key(|e| std::cmp::Reverse(e.at));
        all.truncate(ACTIVITY_SHOWN);
        all
    });
    panel()
        .test_id("activity")
        .child(card_head(
            "Activity",
            btn_sm("Logs", Variant::Ghost)
                .test_id("activity-logs")
                .on_press(move || store.open(Page::Logs)),
        ))
        .child(dynamic(move || {
            let list = lines.get();
            if list.is_empty() {
                return view()
                    .p(px(16.0))
                    .child(muted(
                        "Nothing yet: what you start, stop and install shows here.",
                    ))
                    .into_element();
            }
            view()
                .py(px(6.0))
                .children(list.into_iter().map(activity_line))
                .into_element()
        }))
}

fn activity_line(line: Line) -> impl IntoElement {
    let tone = match line.tone {
        Tone::Success => colors::OK,
        Tone::Warning => colors::WARN,
        Tone::Error => colors::BAD,
    };
    let stamp = wsv_core::fsutil::local_datetime(line.at);
    // "2026-12-21 14:03:09" → "14:03".
    let time = stamp.get(11..16).unwrap_or(&stamp).to_owned();
    view()
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .px(px(16.0))
        .py(px(7.0))
        .child(
            mono(time)
                .flex_shrink_0()
                .text_size(px(12.0))
                .text_color(colors::TEXT_FAINT),
        )
        .child(dot(tone).size(px(6.0)))
        .child(
            text(line.message)
                .flex_1()
                .min_w(px(0.0))
                .number_of_lines(1)
                .text_size(px(13.0))
                .text_color(colors::TEXT_MUTED),
        )
}
