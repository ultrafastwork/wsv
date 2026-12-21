//! The services at a glance: a summary of the stack with the actions on
//! all of it, then one card each with its live state and the actions that
//! change it; the Nginx configuration test.

use crate::backend::Action;
use crate::model::{Svc, tally, tally_label};
use crate::store::{Page, Store, store};
use crate::ui::{
    Variant, badge, card, heading, hero, ibtn, icon, icon_btn, icons, mono, muted, section,
    status_pill, theme as colors, tile, well,
};
use nsh_core::element::AdaptiveColor;
use nsh_core::prelude::*;
use wsv_core::ServiceKind;
use wsv_core::service::State;

/// The result of the last `nginx -t`.
#[derive(Debug, Clone, PartialEq)]
struct ConfigTest {
    ok: bool,
    output: String,
}

/// Cards are at least this wide; the grid fits as many columns as it can.
const CARD_MIN_WIDTH: f32 = 330.0;

pub fn dashboard() -> impl IntoElement {
    let store = store();
    let test = signal(None::<ConfigTest>);
    let testing = signal(false);
    let subtitle = move || {
        store.status_error.get().map_or_else(
            || {
                if store.pushed.get() {
                    "Live status from wsvd, which keeps the services you start running.".to_owned()
                } else {
                    "Live status, refreshed every second.".to_owned()
                }
            },
            |e| format!("Status unavailable: {e}"),
        )
    };
    view()
        .gap_6()
        .child(heading("Dashboard", subtitle))
        .child(summary(store, test, testing))
        .child(when(
            move || test.with(Option::is_some),
            move || config_result(test),
        ))
        .child(section("Services"))
        .child(
            view()
                .grid()
                .grid_template_columns(format!("repeat(auto-fit, minmax({CARD_MIN_WIDTH}px, 1fr))"))
                .gap_4()
                .children(ServiceKind::ALL.map(|kind| {
                    // Redis, Valkey and Mailpit appear once installed (Stack page).
                    let shown = computed(move || {
                        kind.is_core() || store.service(kind).is_some_and(|s| s.shown())
                    });
                    when(
                        move || shown.get(),
                        move || service_card(store, kind, false),
                    )
                })),
        )
}

/// The headline (how much runs) and the actions on the whole stack.
fn summary(
    store: Store,
    test: Signal<Option<ConfigTest>>,
    testing: Signal<bool>,
) -> impl IntoElement {
    let counts = computed(move || store.services.with(|list: &Vec<Svc>| tally(list)));
    hero().child(
        view()
            .flex_row()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_5()
            .child(
                view()
                    .gap_2()
                    .min_w(px(220.0))
                    .child(section("Local stack"))
                    .child(
                        text(move || tally_label(counts.get()))
                            .text_2xl()
                            .font_weight(FontWeight::BOLD)
                            .text_color(colors::TEXT),
                    )
                    .child(muted(
                        "Nginx, PHP and MySQL, plus Redis or Valkey and Mailpit once installed.",
                    )),
            )
            .child(
                view()
                    .flex_row()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        ibtn(icons::PLAY, "Start all", Variant::Primary)
                            .test_id("start-all")
                            .disabled(move || store.busy())
                            .on_press(move || store.act_all(Action::Start)),
                    )
                    .child(
                        ibtn(icons::STOP, "Stop all", Variant::Secondary)
                            .test_id("stop-all")
                            .disabled(move || store.busy())
                            .on_press(move || store.act_all(Action::Stop)),
                    )
                    .child(
                        ibtn(
                            icons::HEALTH,
                            move || {
                                if testing.get() {
                                    "Testing…"
                                } else {
                                    "Test Nginx config"
                                }
                            },
                            Variant::Secondary,
                        )
                        .test_id("test-nginx")
                        .disabled(move || testing.get())
                        .on_press(move || test_config(store, test, testing)),
                    ),
            ),
    )
}

fn test_config(store: Store, test: Signal<Option<ConfigTest>>, testing: Signal<bool>) {
    testing.set(true);
    let backend = store.backend();
    spawn(async move {
        let result = blocking(move || backend.test_nginx()).await;
        testing.set(false);
        test.set(Some(match result {
            Ok(Ok(output)) => ConfigTest { ok: true, output },
            Ok(Err(e)) => ConfigTest {
                ok: false,
                output: e.message,
            },
            Err(e) => ConfigTest {
                ok: false,
                output: e.to_string(),
            },
        }));
    });
}

fn config_result(test: Signal<Option<ConfigTest>>) -> impl IntoElement {
    let ok = move || test.with(|t| t.as_ref().is_some_and(|t| t.ok));
    let tone = move || if ok() { colors::OK } else { colors::BAD };
    card()
        .bg(move || tone().opacity(0.06))
        .border_color(move || tone().opacity(0.28))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_3()
                .child(dynamic(move || {
                    let glyph = if ok() { icons::CHECK } else { icons::ERROR };
                    icon(glyph, 14.0, tone()).into_element()
                }))
                .child(
                    text(move || {
                        if ok() {
                            "Nginx configuration is valid"
                        } else {
                            "Nginx configuration has errors"
                        }
                    })
                    .flex_1()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tone),
                )
                .child(
                    ibtn(icons::CLOSE, "Close", Variant::Ghost)
                        .test_id("close-test")
                        .on_press(move || test.set(None)),
                ),
        )
        .child(well().child(mono(move || {
            test.with(|t| t.as_ref().map(|t| t.output.clone()).unwrap_or_default())
        })))
}

fn state_color(state: Option<(bool, State)>) -> AdaptiveColor {
    match state {
        Some((_, State::Running)) => colors::OK,
        Some((_, State::Degraded)) => colors::WARN,
        Some((false, State::Stopped)) => colors::WARN,
        _ => colors::IDLE,
    }
}

/// A service's card: its state and the actions on it. On the Dashboard its
/// gear (Manage) leads to the service's page; `on_stack`: it is on that
/// page, so it leads to the service's logs instead.
pub(super) fn service_card(store: Store, kind: ServiceKind, on_stack: bool) -> impl IntoElement {
    // This card's service only: other services' changes don't reach it.
    let svc = computed(move || store.service(kind));
    // Its state alone: the pill is made again only when that changes.
    let state = computed(move || svc.with(|s| s.as_ref().map(|s| (s.installed, s.state))));
    let running = move || svc.with(|s| s.as_ref().is_some_and(Svc::running));
    let installed = move || svc.with(|s| s.as_ref().is_none_or(|s| s.installed));
    let id = kind.id();
    card()
        .test_id(id)
        .transition()
        .hover(|s| s.bg(colors::SURFACE_HOVER))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_3()
                .child(tile(kind, 44.0))
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .gap(px(2.0))
                        .child(
                            text(kind.display_name())
                                .text_base()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(colors::TEXT)
                                .number_of_lines(1),
                        )
                        .child(
                            text(move || {
                                svc.with(|s| {
                                    s.as_ref()
                                        .and_then(|s| s.version.clone())
                                        .map(|v| format!("v{v}"))
                                        .unwrap_or_default()
                                })
                            })
                            .text_xs()
                            .tabular_nums()
                            .text_color(colors::TEXT_MUTED),
                        ),
                )
                .child(dynamic(move || {
                    let st = state.get();
                    let label = svc.with(|s| s.as_ref().map_or("Checking…", Svc::state_label));
                    status_pill(label, state_color(st)).into_element()
                }))
                // Its settings, config files and versions: the Stack page.
                .children((!on_stack).then(|| {
                    icon_btn(icons::SETTINGS, "Manage", |b| {
                        b.test_id(&format!("manage-{id}"))
                            .on_press(move || store.show(Page::Stack, kind))
                    })
                })),
        )
        .child(
            mono(move || svc.with(|s| s.as_ref().map(Svc::summary).unwrap_or_default()))
                .text_color(colors::TEXT_MUTED),
        )
        // Only when there is something to show: an empty row would still
        // take the card's gap and leave blank space at the bottom.
        .child(when(
            move || svc.with(|s| s.as_ref().is_some_and(|s| !s.issues.is_empty())),
            move || {
                dynamic(move || {
                    let lines =
                        svc.with(|s| s.as_ref().map(|s| s.issues.clone()).unwrap_or_default());
                    view()
                        .gap_2()
                        .p_3()
                        .rounded(px(10.0))
                        .bg(colors::WARN.opacity(0.08))
                        .children(lines.into_iter().map(|line| {
                            view()
                                .flex_row()
                                .items_start()
                                .gap_2()
                                .child(icon(icons::WARNING, 12.0, colors::WARN).pt(px(3.0)))
                                .child(text(line).flex_1().text_sm().text_color(colors::WARN))
                        }))
                        .into_element()
                })
            },
        ))
        .child(when(
            move || svc.with(|s| s.as_ref().is_some_and(|s| !s.details.is_empty())),
            move || {
                dynamic(move || {
                    let details =
                        svc.with(|s| s.as_ref().map(|s| s.details.clone()).unwrap_or_default());
                    view()
                        .flex_row()
                        .flex_wrap()
                        .gap_2()
                        .children(
                            details
                                .into_iter()
                                .map(|(k, v)| badge(format!("{k}: {v}"), colors::IDLE)),
                        )
                        .into_element()
                })
            },
        ))
        .child(when(
            move || !installed(),
            move || {
                view()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(badge("Not installed", colors::WARN))
                    .children((!on_stack).then(|| {
                        ibtn(icons::DOWNLOAD, "Install…", Variant::Ghost)
                            .test_id(&format!("install-{id}"))
                            .on_press(move || store.show(Page::Stack, kind))
                    }))
            },
        ))
        // The actions sit at the bottom: the same height in every card of a
        // grid row, however much each one shows above them.
        .child(view().flex_1())
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .gap_2()
                .child(
                    ibtn(icons::PLAY, "Start", Variant::Primary)
                        .test_id(&format!("start-{id}"))
                        .disabled(move || store.busy() || running() || !installed())
                        .on_press(move || store.act(kind, Action::Start)),
                )
                .child(
                    ibtn(icons::STOP, "Stop", Variant::Secondary)
                        .test_id(&format!("stop-{id}"))
                        .disabled(move || store.busy() || !running())
                        .on_press(move || store.act(kind, Action::Stop)),
                )
                .child(
                    ibtn(icons::REFRESH, "Restart", Variant::Secondary)
                        .test_id(&format!("restart-{id}"))
                        .disabled(move || store.busy() || !installed())
                        .on_press(move || store.act(kind, Action::Restart)),
                )
                .child(when(
                    move || running() && svc.with(|s| s.as_ref().is_some_and(|s| s.url.is_some())),
                    move || {
                        ibtn(icons::OPEN, "Open", Variant::Ghost)
                            .test_id(&format!("open-{id}"))
                            .on_press(move || {
                                if let Some(url) =
                                    svc.with(|s| s.as_ref().and_then(|s| s.url.clone()))
                                {
                                    store.open_link(url);
                                }
                            })
                    },
                ))
                // At the end of the row.
                .children(on_stack.then(|| view().flex_1()))
                .children(on_stack.then(|| {
                    ibtn(icons::DOCUMENT, "Logs", Variant::Ghost)
                        .test_id(&format!("logs-of-{id}"))
                        .on_press(move || store.show(Page::Logs, kind))
                })),
        )
}
