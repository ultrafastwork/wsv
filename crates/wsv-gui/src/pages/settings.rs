//! How wsv itself runs here: the supervisor (wsvd) and its options, what it
//! did lately, the local CA of HTTPS sites, and where wsv keeps its files.
//! Options are saved as they change. A service's own settings (MySQL's root
//! password, its config files) are on the Stack page.

use crate::backend::Action;
use crate::model::{Ca, Sup};
use crate::store::{Store, Tone, UpdateState, store};
use crate::ui::{
    Variant, card, card_header, check, heading, ibtn, icon, icons, mono, monogram, muted, section,
    status_pill, theme as colors, warning,
};
use nsh_core::file_dialog::OpenDialog;
use nsh_core::prelude::*;
use std::path::PathBuf;
use std::time::Duration;
use wsv_core::config::Origin;
use wsv_core::fsutil;
use wsv_core::site::root::RootInfo;
use wsv_core::supervisor::Level;

/// While the supervisor doesn't push (it isn't running), ask how it is.
const POLL_EVERY: Duration = Duration::from_secs(2);
/// Cards are at least this wide; two fit side by side on a wide window.
const CARD_MIN_WIDTH: f32 = 420.0;

pub fn settings() -> impl IntoElement {
    let store = store();
    store.load_settings();
    store.poll_supervisor();
    set_interval(POLL_EVERY, move || store.poll_supervisor());

    view()
        .gap_6()
        .child(heading(
            "Settings",
            "How wsv itself runs on this computer; each service's own settings are on the Stack page. Changes are saved at once.",
        ))
        .child(section("wsv"))
        .child(updates_card(store))
        .child(section("Supervisor"))
        .child(
            view()
                .grid()
                .grid_template_columns(format!("repeat(auto-fit, minmax({CARD_MIN_WIDTH}px, 1fr))"))
                .gap_4()
                .child(supervisor_card(store))
                .child(activity_card(store)),
        )
        // Side by side on a wide window, each under its own label.
        .child(
            view()
                .grid()
                .grid_template_columns(format!("repeat(auto-fit, minmax({CARD_MIN_WIDTH}px, 1fr))"))
                .gap_4()
                .child(
                    view()
                        .gap_6()
                        .child(section("HTTPS"))
                        .child(ca_card(store).flex_1()),
                )
                .child(
                    view()
                        .gap_6()
                        .child(section("Locations"))
                        .child(locations_card(store).flex_1()),
                ),
        )
}

fn supervisor_card(store: Store) -> impl IntoElement {
    let sup = computed(move || store.supervisor.with(|s| s.as_ref().map(Sup::from)));
    let running = move || sup.with(Option::is_some);
    let auto = signal(false);
    let restart = signal(true);
    // The saved settings, once read (and again after a failed save).
    effect(move || {
        if let Some(s) = store.settings.get() {
            untracked(|| {
                if auto.get() != s.supervisor.auto_start {
                    auto.set(s.supervisor.auto_start);
                }
                if restart.get() != s.supervisor.restart_crashed {
                    restart.set(s.supervisor.restart_crashed);
                }
            });
        }
    });
    // What the user ticks is saved (nothing happens while it matches).
    effect(move || {
        let (a, r) = (auto.get(), restart.get());
        if let Some(mut s) = untracked(|| store.settings.get()) {
            s.supervisor.auto_start = a;
            s.supervisor.restart_crashed = r;
            store.save_settings(s);
        }
    });

    card()
        .test_id("supervisor")
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_3()
                .child(monogram("WD", 44.0))
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .gap(px(2.0))
                        .child(
                            text("wsvd")
                                .text_base()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(colors::TEXT),
                        )
                        .child(
                            text("Keeps the services you start running")
                                .text_xs()
                                .text_color(colors::TEXT_MUTED),
                        ),
                )
                .child(dynamic(move || {
                    let (label, tone) = if running() {
                        ("Running", colors::OK)
                    } else {
                        ("Stopped", colors::IDLE)
                    };
                    status_pill(label, tone).into_element()
                })),
        )
        .child(dynamic(move || {
            let Some(s) = sup.get() else {
                return muted(
                    "Not running. The services work as usual, but nothing restarts one that stops.",
                )
                .into_element();
            };
            view()
                .gap_2()
                .child(mono(s.summary.clone()).text_color(colors::TEXT_MUTED))
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .gap_2()
                        .child(text("Keeps").text_sm().text_color(colors::TEXT_FAINT))
                        .child(text(s.keeps.clone()).text_sm().text_color(colors::TEXT)),
                )
                .children(s.outdated.clone().map(|line| warning(line, colors::WARN)))
                .children(s.gave_up.iter().map(|name| {
                    warning(
                        format!("{name} kept stopping, so wsvd gave up restarting it. Start it to try again."),
                        colors::WARN,
                    )
                }))
                .into_element()
        }))
        .child(
            view()
                .gap_3()
                .pt_4()
                .border_t_1()
                .border_color(colors::BORDER)
                .child(option(
                    check("Start wsvd automatically", auto).test_id("auto-start"),
                    "With Start (here or `wsv stack start`), and when this app opens.",
                ))
                .child(option(
                    check("Restart services that stop unexpectedly", restart)
                        .test_id("restart-crashed"),
                    "Right away, then with growing pauses; it gives up after 5 restarts in 10 minutes. Off: it only notices and logs it.",
                )),
        )
        .child(view().flex_1())
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .gap_2()
                .child(
                    ibtn(icons::PLAY, "Start", Variant::Primary)
                        .test_id("start-wsvd")
                        .disabled(move || store.busy() || running())
                        .on_press(move || store.supervisor_job(Action::Start)),
                )
                .child(
                    ibtn(icons::STOP, "Stop", Variant::Secondary)
                        .test_id("stop-wsvd")
                        .disabled(move || store.busy() || !running())
                        .on_press(move || store.supervisor_job(Action::Stop)),
                )
                .child(
                    ibtn(icons::REFRESH, "Restart", Variant::Secondary)
                        .test_id("restart-wsvd")
                        .disabled(move || store.busy() || !running())
                        .on_press(move || store.supervisor_job(Action::Restart)),
                )
                .child(
                    ibtn(icons::DOCUMENT, "Open log", Variant::Ghost)
                        .test_id("wsvd-log")
                        .on_press(move || store.open_file(store.backend().supervisor_log())),
                ),
        )
}

/// wsv's own version and its updates (signed releases, see `update.rs`).
fn updates_card(store: Store) -> impl IntoElement {
    // Whether this copy may replace itself (a release install), and why not.
    let installable = signal(None::<Result<(), String>>);
    let backend = store.backend();
    spawn(async move {
        if let Ok(r) = blocking(move || backend.can_update()).await {
            installable.set(Some(r.map_err(|e| e.message)));
        }
    });
    let state = store.update;
    let offer = move || match state.get() {
        UpdateState::Available(o) => Some(o),
        _ => None,
    };
    let can = move || installable.with(|i| matches!(i, Some(Ok(()))));

    card()
        .test_id("updates")
        .child(card_header(
            "UP",
            "Updates",
            "Signed releases of wsv: this app and the wsv command",
            dynamic(move || {
                let (label, tone) = match state.get() {
                    UpdateState::Unknown => ("Not checked", colors::IDLE),
                    UpdateState::Checking => ("Checking…", colors::IDLE),
                    UpdateState::UpToDate => ("Up to date", colors::OK),
                    UpdateState::Available(_) => ("Update available", colors::WARN),
                    UpdateState::Failed(_) => ("Couldn't check", colors::BAD),
                };
                status_pill(label, tone).into_element()
            }),
        ))
        .child(dynamic(move || {
            let line = match state.get() {
                UpdateState::Unknown | UpdateState::Checking => {
                    format!("This is wsv {}.", wsv_core::VERSION)
                }
                UpdateState::UpToDate => {
                    format!("wsv {} is the newest release.", wsv_core::VERSION)
                }
                UpdateState::Available(o) => format!(
                    "wsv {} is available (this is {}). It brings the newest stack releases with it.",
                    o.version,
                    wsv_core::VERSION
                ),
                UpdateState::Failed(e) => e,
            };
            view()
                .gap_2()
                .child(muted(line))
                .children(
                    offer()
                        .and_then(|o| o.notes)
                        .map(|n| mono(n).text_color(colors::TEXT_FAINT)),
                )
                .into_element()
        }))
        .child(dynamic(move || match installable.get() {
            Some(Err(why)) => warning(why, colors::WARN).into_element(),
            _ => view().into_element(),
        }))
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .gap_2()
                .child(
                    ibtn(icons::REFRESH, "Check now", Variant::Secondary)
                        .test_id("check-update")
                        .disabled(move || state.get() == UpdateState::Checking)
                        .on_press(move || store.check_update()),
                )
                .child(when(
                    move || offer().is_some(),
                    move || {
                        ibtn(
                            icons::DOWNLOAD,
                            move || {
                                format!(
                                    "Install {} and restart",
                                    offer().map(|o| o.version).unwrap_or_default()
                                )
                            },
                            Variant::Primary,
                        )
                        .test_id("install-update")
                        .disabled(move || store.busy() || !can())
                        .on_press(move || {
                            if let Some(o) = untracked(offer) {
                                store.install_update(o);
                            }
                        })
                    },
                )),
        )
}

/// A check box with a line under it that says what it does.
fn option(control: impl IntoElement, caption: &'static str) -> View {
    view().gap_1().child(control).child(
        text(caption)
            .text_xs()
            .text_color(colors::TEXT_FAINT)
            .pl(px(26.0)),
    )
}

fn activity_card(store: Store) -> impl IntoElement {
    let sup = computed(move || store.supervisor.with(|s| s.as_ref().map(Sup::from)));
    card()
        .test_id("activity")
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_3()
                .child(icon(icons::SHIELD, 14.0, colors::RING))
                .child(
                    text("Recent activity")
                        .flex_1()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(colors::TEXT),
                )
                .child(muted("Newest first")),
        )
        .child(dynamic(move || {
            let events = sup.with(|s| s.as_ref().map(|s| s.events.clone()));
            match events {
                None => muted("wsvd isn't running, so nothing is recorded.").into_element(),
                Some(list) if list.is_empty() => muted("Nothing yet.").into_element(),
                Some(list) => view()
                    .gap_3()
                    .children(list.into_iter().map(|(when, message, level)| {
                        let tone = match level {
                            Level::Info => colors::TEXT_MUTED,
                            Level::Warn => colors::WARN,
                            Level::Error => colors::BAD,
                        };
                        view()
                            .gap(px(2.0))
                            .child(mono(when).text_color(colors::TEXT_FAINT))
                            .child(text(message).text_sm().text_color(tone))
                    }))
                    .into_element(),
            }
        }))
}

/// The local certificate authority of HTTPS sites (`wsv config ca`).
fn ca_card(store: Store) -> View {
    let ca = signal(None::<Result<Ca, String>>);
    effect(move || {
        store.changes.get();
        let backend = store.backend();
        spawn(async move {
            if let Ok(r) = blocking(move || backend.ca_status()).await {
                ca.set(Some(
                    r.as_ref().map(Ca::from).map_err(|e| e.message.clone()),
                ));
            }
        });
    });
    let shown = move || ca.with(|c| c.as_ref().and_then(|c| c.as_ref().ok()).cloned());
    let trusted = move || shown().is_some_and(|c| c.trusted == Some(true));

    card()
        .test_id("ca")
        .child(card_header(
            "CA",
            "Local certificate authority",
            "Signs the certificates of HTTPS sites",
            dynamic(move || {
                let (label, tone) = match shown() {
                    None => ("…", colors::IDLE),
                    Some(c) if !c.exists => ("Not made yet", colors::IDLE),
                    Some(c) => match c.trusted {
                        Some(true) => ("Trusted", colors::OK),
                        Some(false) => ("Not trusted", colors::WARN),
                        None => ("Unknown", colors::WARN),
                    },
                };
                status_pill(label, tone).into_element()
            }),
        ))
        .child(dynamic(move || {
            match ca.get() {
                None => view().into_element(),
                Some(Err(e)) => text(e).text_sm().text_color(colors::BAD).into_element(),
                Some(Ok(c)) if !c.exists => muted(
                    "It is made with the first HTTPS site, or now with Make and trust. Browsers then accept the sites' certificates.",
                )
                .into_element(),
                Some(Ok(c)) => view()
                    .gap_2()
                    .child(text(c.name.clone()).text_sm().text_color(colors::TEXT))
                    .children(c.rows.iter().map(|(label, value)| {
                        view()
                            .flex_row()
                            .items_start()
                            .gap_3()
                            .child(
                                text(*label)
                                    .w(px(90.0))
                                    .flex_shrink_0()
                                    .text_xs()
                                    .text_color(colors::TEXT_FAINT),
                            )
                            .child(mono(value.clone()).flex_1().min_w(px(0.0)))
                    }))
                    .children((c.trusted == Some(false)).then(|| {
                        warning(
                            "Not trusted: browsers warn about the HTTPS sites until it is.".to_owned(),
                            colors::WARN,
                        )
                    }))
                    .child(
                        text(wsv_core::platform::BROWSER_TRUST_NOTE)
                            .text_xs()
                            .text_color(colors::TEXT_FAINT),
                    )
                    .into_element(),
            }
        }))
        .child(view().flex_1())
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .gap_2()
                .child(when(
                    move || shown().is_some() && !trusted(),
                    move || {
                        let label = if shown().is_some_and(|c| c.exists) {
                            "Trust"
                        } else {
                            "Make and trust"
                        };
                        ibtn(icons::SHIELD, label, Variant::Primary)
                            .test_id("trust-ca")
                            .disabled(move || store.busy())
                            .on_press(move || {
                                store.run_job("Trust the local CA", |b, _| b.trust_ca(true));
                            })
                    },
                ))
                .child(when(trusted, move || {
                    ibtn(icons::CLOSE, "Remove trust", Variant::Secondary)
                        .test_id("untrust-ca")
                        .disabled(move || store.busy())
                        .on_press(move || {
                            store.run_job("Remove trust in the local CA", |b, _| b.trust_ca(false));
                        })
                }))
                .child(when(
                    move || shown().is_some_and(|c| c.exists),
                    move || {
                        ibtn(icons::FOLDER, "Show file", Variant::Ghost)
                            .on_press(move || {
                                if let Some(c) = shown() {
                                    store.show_in_folder(PathBuf::from(c.cert));
                                }
                            })
                    },
                )),
        )
}

fn locations_card(store: Store) -> View {
    let rows = signal(Vec::<(String, String)>::new());
    let root = signal(None::<RootInfo>);
    // Again after every job: changing the document root is one.
    effect(move || {
        store.changes.get();
        let backend = store.backend();
        spawn(async move {
            if let Ok((list, info)) =
                blocking(move || (backend.locations(), backend.document_root())).await
            {
                rows.set(list);
                root.set(info);
            }
        });
    });
    card()
        .test_id("locations")
        .child(dynamic(move || {
            view()
                .gap_3()
                .children(rows.get().into_iter().map(|(label, path)| {
                    let open = PathBuf::from(&path);
                    location_row(&label, mono(path).flex_1().min_w(px(200.0))).child(
                        ibtn(icons::FOLDER, "Show", Variant::Ghost)
                            .on_press(move || store.show_in_folder(open.clone())),
                    )
                }))
                .into_element()
        }))
        .child(dynamic(move || match root.get() {
            Some(info) => document_root_row(store, info).into_element(),
            None => view().into_element(),
        }))
}

/// A label, then what it names (then its buttons, added by the caller).
fn location_row(label: &str, value: impl IntoElement) -> View {
    view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_3()
        .child(
            text(label.to_owned())
                .w(px(140.0))
                .text_sm()
                .text_color(colors::TEXT_MUTED),
        )
        .child(value)
}

/// The one location the user picks: where new sites go.
fn document_root_row(store: Store, info: RootInfo) -> View {
    let path = fsutil::posix(&info.path);
    let (caption, tone) = match info.origin {
        Origin::Default => (
            "Where new sites go (the default). Sites already made stay where they are.".to_owned(),
            colors::TEXT_FAINT,
        ),
        Origin::EnvFile => (
            format!(
                "Where new sites go, saved in {}. Sites already made stay where they are.",
                fsutil::posix(&info.env_file)
            ),
            colors::TEXT_FAINT,
        ),
        Origin::Environment => (
            "Set by the DOCUMENT_ROOT environment variable, which wins over wsv's settings: change it there.".to_owned(),
            colors::WARN,
        ),
    };
    let caption = if info.exists {
        caption
    } else {
        format!("{caption} The folder doesn't exist yet: it is made with the first site.")
    };
    let locked = info.origin == Origin::Environment;
    let custom = info.origin == Origin::EnvFile;
    let start = info.path.clone();
    let open = info.path.clone();
    let value = view()
        .flex_1()
        .min_w(px(200.0))
        .gap(px(2.0))
        .child(mono(path).test_id("document-root"))
        .child(text(caption).text_xs().text_color(tone));
    location_row("Document root", value)
        .pt_3()
        .border_t_1()
        .border_color(colors::BORDER)
        .child(
            ibtn(icons::EDIT, "Change…", Variant::Secondary)
                .test_id("change-document-root")
                .disabled(move || locked || store.busy())
                .on_press(move || pick_document_root(store, start.clone())),
        )
        .children(custom.then(|| {
            ibtn(icons::REFRESH, "Use default", Variant::Ghost)
                .test_id("reset-document-root")
                .disabled(move || store.busy())
                .on_press(move || {
                    store.run_job("Use the default document root", |b, _| {
                        b.set_document_root(None)
                    });
                })
        }))
        .child(
            ibtn(icons::FOLDER, "Show", Variant::Ghost)
                .disabled(move || !info.exists)
                .on_press(move || store.show_in_folder(open.clone())),
        )
}

/// The system's folder picker; the folder picked becomes the document root.
fn pick_document_root(store: Store, current: PathBuf) {
    // The shell takes only native separators for the start folder.
    let native = PathBuf::from(fsutil::posix(&current).replace('/', std::path::MAIN_SEPARATOR_STR));
    let mut dialog = OpenDialog::folders()
        .title("Choose the document root: where new sites go")
        .button_label("Use this folder");
    if let Some(dir) = native.ancestors().find(|p| p.is_dir()) {
        dialog = dialog.directory(dir.to_path_buf());
    }
    spawn(async move {
        match pick_paths(dialog).await {
            Ok(Some(paths)) => {
                if let Some(p) = paths.first() {
                    let p = fsutil::posix(p);
                    store.run_job("Change the document root", move |b, _| {
                        b.set_document_root(Some(&p))
                    });
                }
            }
            Ok(None) => {}
            Err(e) => store.notify(
                Tone::Error,
                format!("Could not show the picker: {e}"),
                Vec::new(),
                Some("Change it with: wsv config document-root <folder>".to_owned()),
            ),
        }
    });
}
