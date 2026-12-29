//! How wsv itself runs here: its updates and the document root, the
//! supervisor (wsvd), its options and what it did lately, the local CA of
//! HTTPS sites, and where wsv keeps its files. One card per group, all as wide,
//! one under another, with the group's name in its head.
//! Options are saved as they change. A service's own settings (MySQL's root
//! password, its config files) are on its page.

use crate::backend::Action;
use crate::model::{Ca, Sup};
use crate::shell::{self, header, page};
use crate::store::{Store, Tone, UpdateState, store};
use crate::ui::theme::{self as colors, size};
use crate::ui::{
    Variant, btn_sm, bubble, card_head, ibtn_sm, icons, mono, panel, setting, setting_caption,
    setting_item, status_pill, toggle, warning,
};
use nsh_core::EllipsizeMode;
use nsh_core::file_dialog::OpenDialog;
use nsh_core::prelude::*;
use std::path::PathBuf;
use std::time::Duration;
use wsv_core::config::Origin;
use wsv_core::fsutil;
use wsv_core::settings::Settings;
use wsv_core::site::root::RootInfo;
use wsv_core::supervisor::Level;

/// While the supervisor doesn't push (it isn't running), ask how it is.
const POLL_EVERY: Duration = Duration::from_secs(2);

pub fn settings() -> impl IntoElement {
    let store = store();
    store.load_settings();
    store.poll_supervisor();
    set_interval(POLL_EVERY, move || store.poll_supervisor());

    page(
        header(
            view()
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .child(shell::title("Settings"))
                .child(mono(format!("wsv {}", wsv_core::VERSION)).text_color(colors::TEXT_FAINT)),
            view(),
        ),
        shell::body(
            size::SETTINGS_MAX,
            view()
                .gap(px(size::COL_GAP))
                .child(group(
                    "general",
                    "General",
                    view(),
                    view()
                        .child(updates_item(store))
                        .child(option_item(
                            store,
                            "download-updates",
                            "Download updates in the background",
                            "A newer wsv is downloaded when a check finds it. It installs only when you say so.",
                            |s| &mut s.updates.download,
                        ))
                        .child(document_root_item(store)),
                ))
                .child(supervisor_group(store))
                .child(ca_group(store))
                .child(group("files", "Files", view(), locations_items(store))),
        ),
    )
}

/// A group of settings: a card like the other screens', its name (and
/// `controls` about all of it) in the head, `rows` under it.
fn group(id: &str, name: &'static str, controls: impl IntoElement, rows: impl IntoElement) -> View {
    panel()
        .test_id(&format!("settings-{id}"))
        .child(card_head(name, controls))
        .child(
            view()
                .py(px(size::SETTINGS_ROWS_PAD.0))
                .px(px(size::SETTINGS_ROWS_PAD.1))
                .child(rows),
        )
}
/// The buttons (and state) at a row's end.
fn actions() -> View {
    view().flex_row().flex_wrap().items_center().gap_2()
}

/// wsv's own version and its updates (signed releases, see `update.rs`).
fn updates_item(store: Store) -> impl IntoElement {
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
    // Found, but the user doesn't want to hear about it.
    let skipped = move || {
        offer().is_some() && store.settings.with(Option::is_some) && store.offer().is_none()
    };
    let can = move || installable.with(|i| matches!(i, Some(Ok(()))));
    let notes = move || offer().and_then(|o| o.notes);
    let refusal = move || installable.with(|i| i.as_ref().and_then(|r| r.clone().err()));

    let ready = move |v: &str| store.downloaded.with(|d| d.as_deref() == Some(v));
    let line = move || match state.get() {
        UpdateState::Unknown | UpdateState::Checking => {
            format!("This is wsv {}.", wsv_core::VERSION)
        }
        UpdateState::UpToDate => format!("wsv {} is the newest release.", wsv_core::VERSION),
        UpdateState::Available(o) if skipped() => format!(
            "wsv {} is available, but you skipped it (this is {}). wsv tells you about the next one.",
            o.version,
            wsv_core::VERSION
        ),
        UpdateState::Available(o) => format!(
            "wsv {} is available{} (this is {}). It brings the newest stack releases with it.",
            o.version,
            if ready(&o.version) {
                " and downloaded"
            } else {
                ""
            },
            wsv_core::VERSION
        ),
        UpdateState::Failed(e) => e,
    };
    let controls = actions()
        .child(dynamic(move || {
            let (label, tone) = match state.get() {
                UpdateState::Unknown => ("Not checked", colors::IDLE),
                UpdateState::Checking => ("Checking…", colors::IDLE),
                UpdateState::UpToDate => ("Up to date", colors::OK),
                UpdateState::Available(_) if skipped() => ("Skipped", colors::IDLE),
                UpdateState::Available(_) => ("Update available", colors::WARN),
                UpdateState::Failed(_) => ("Couldn't check", colors::BAD),
            };
            status_pill(label, tone).into_element()
        }))
        .child(
            ibtn_sm(icons::REFRESH, "Check now", Variant::Secondary)
                .test_id("check-update")
                .disabled(move || state.get() == UpdateState::Checking)
                .on_press(move || store.check_update()),
        )
        .child(when(
            move || offer().is_some() && !skipped(),
            move || {
                btn_sm("Skip this version", Variant::Ghost)
                    .test_id("skip-update")
                    .disabled(move || store.busy() || store.settings.with(Option::is_none))
                    .on_press(move || store.skip_update(untracked(offer).map(|o| o.version)))
            },
        ))
        .child(when(skipped, move || {
            btn_sm("Don't skip", Variant::Secondary)
                .test_id("unskip-update")
                .on_press(move || store.skip_update(None))
        }))
        .child(when(
            move || offer().is_some(),
            move || {
                ibtn_sm(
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
        ));

    setting_item()
        .test_id("updates")
        .child(setting("Updates", setting_caption(line), controls))
        .child(when(
            move || notes().is_some(),
            move || mono(move || notes().unwrap_or_default()).text_color(colors::TEXT_FAINT),
        ))
        .child(when(
            move || refusal().is_some(),
            move || {
                dynamic(move || warning(refusal().unwrap_or_default(), colors::WARN).into_element())
            },
        ))
}

/// The supervisor: its state, its options, what it did lately.
fn supervisor_group(store: Store) -> View {
    let sup = computed(move || store.supervisor.with(|s| s.as_ref().map(Sup::from)));
    let running = move || sup.with(Option::is_some);
    let warnings = move || {
        sup.with(|s| {
            s.as_ref().map_or_else(Vec::new, |s| {
                s.outdated
                    .iter()
                    .cloned()
                    .chain(s.gave_up.iter().map(|name| {
                        format!("{name} kept stopping, so wsvd gave up restarting it. Start it to try again.")
                    }))
                    .collect()
            })
        })
    };

    let about = dynamic(move || match sup.get() {
        None => setting_caption(
            "Not running. The services work as usual, but nothing restarts one that stops.",
        )
        .into_element(),
        Some(s) => view()
            .gap(px(2.0))
            .child(mono(s.summary.clone()).text_size(px(12.0)))
            .child(
                view()
                    .flex_row()
                    .gap_1()
                    .child(setting_caption("Keeps").flex_shrink_0())
                    .child(
                        setting_caption(s.keeps.clone())
                            .flex_1()
                            .min_w(px(0.0))
                            .text_color(colors::TEXT_MUTED),
                    ),
            )
            .into_element(),
    });
    let controls = actions()
        .child(dynamic(move || {
            let (label, tone) = if running() {
                ("Running", colors::OK)
            } else {
                ("Stopped", colors::IDLE)
            };
            status_pill(label, tone).into_element()
        }))
        // Only what can be done now.
        .child(when(
            move || !running(),
            move || {
                ibtn_sm(icons::PLAY, "Start", Variant::Secondary)
                    .test_id("start-wsvd")
                    .disabled(move || store.busy())
                    .on_press(move || store.supervisor_job(Action::Start))
            },
        ))
        .child(when(running, move || {
            ibtn_sm(icons::REFRESH, "Restart", Variant::Secondary)
                .test_id("restart-wsvd")
                .disabled(move || store.busy())
                .on_press(move || store.supervisor_job(Action::Restart))
        }))
        .child(when(running, move || {
            ibtn_sm(icons::STOP, "Stop", Variant::Secondary)
                .test_id("stop-wsvd")
                .disabled(move || store.busy())
                .on_press(move || store.supervisor_job(Action::Stop))
        }));

    let rows = view()
        .child(
            setting_item()
                .test_id("supervisor")
                .child(about)
                .child(when(
                    move || !warnings().is_empty(),
                    move || {
                        dynamic(move || {
                            view()
                                .gap_2()
                                .children(
                                    warnings()
                                        .into_iter()
                                        .map(|line| warning(line, colors::WARN)),
                                )
                                .into_element()
                        })
                    },
                )),
        )
        .child(option_item(
            store,
            "auto-start",
            "Start wsvd automatically",
            "With Start (here or `wsv stack start`), and when this app opens.",
            |s| &mut s.supervisor.auto_start,
        ))
        .child(option_item(
            store,
            "restart-crashed",
            "Restart services that stop unexpectedly",
            "Right away, then with growing pauses; it gives up after 5 restarts in 10 minutes. Off: it only notices and logs it.",
            |s| &mut s.supervisor.restart_crashed,
        ))
        .child(activity_item(store, sup));
    group("supervisor", "Supervisor (wsvd)", controls, rows)
}

/// A switch for one of the saved settings (`of` picks it), saved when
/// pressed. It can't be pressed until the settings are read.
fn option_item(
    store: Store,
    id: &'static str,
    title: &'static str,
    caption: &'static str,
    of: fn(&mut Settings) -> &mut bool,
) -> View {
    let on = move || store.settings.get().is_some_and(|mut s| *of(&mut s));
    setting_item().child(setting(
        title,
        setting_caption(caption),
        toggle(on, title, move |b| {
            b.test_id(id)
                .disabled(move || store.settings.with(Option::is_none))
                .on_press(move || {
                    if let Some(mut s) = untracked(|| store.settings.get()) {
                        let value = of(&mut s);
                        *value = !*value;
                        store.save_settings(s);
                    }
                })
        }),
    ))
}

/// What wsvd did lately, newest first; the list can be folded away.
fn activity_item(store: Store, sup: Memo<Option<Sup>>) -> View {
    let open = signal(true);
    let count = move || sup.with(|s| s.as_ref().map(|s| s.events.len()));
    let listed = move || count().is_some_and(|n| n > 0);
    let controls = actions()
        .child(when(listed, move || {
            dynamic(move || {
                let (glyph, label) = if open.get() {
                    (icons::CHEVRON_DOWN, "Hide")
                } else {
                    (icons::CHEVRON_RIGHT, "Show")
                };
                ibtn_sm(glyph, label, Variant::Ghost)
                    .test_id("toggle-activity")
                    .on_press(move || open.set(!untracked(|| open.get())))
                    .into_element()
            })
        }))
        .child(
            ibtn_sm(icons::DOCUMENT, "Open log", Variant::Secondary)
                .test_id("wsvd-log")
                .on_press(move || store.open_file(store.backend().supervisor_log())),
        );
    setting_item()
        .test_id("supervisor-activity")
        .child(setting(
            "Recent activity",
            setting_caption(move || match count() {
                None => "wsvd isn't running, so nothing is recorded.",
                Some(0) => "Nothing yet.",
                Some(_) => "Newest first.",
            }),
            controls,
        ))
        .child(when(
            move || listed() && open.get(),
            move || {
                dynamic(move || {
                    let events = sup.with(|s| s.as_ref().map(|s| s.events.clone()));
                    view()
                        .gap_2()
                        .children(events.unwrap_or_default().into_iter().map(
                            |(when, message, level)| {
                                let tone = match level {
                                    Level::Info => colors::TEXT_MUTED,
                                    Level::Warn => colors::WARN,
                                    Level::Error => colors::BAD,
                                };
                                detail_row(
                                    mono(when)
                                        .text_size(px(12.0))
                                        .text_color(colors::TEXT_FAINT),
                                    text(message).text_size(px(13.0)).text_color(tone),
                                )
                            },
                        ))
                        .into_element()
                })
            },
        ))
}

/// A line of a row's details: what it is, then its value.
fn detail_row(label: Text, value: Text) -> View {
    view()
        .flex_row()
        .items_start()
        .gap_3()
        .child(label.w(px(size::KV_LABEL)).flex_shrink_0())
        .child(value.flex_1().min_w(px(0.0)))
}

/// The local certificate authority of HTTPS sites (`wsv config ca`).
fn ca_group(store: Store) -> View {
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
    let exists = move || shown().is_some_and(|c| c.exists);

    let about = dynamic(move || {
        match ca.get() {
        None => setting_caption("Signs the certificates of HTTPS sites.").into_element(),
        Some(Err(e)) => setting_caption(e).text_color(colors::BAD).into_element(),
        Some(Ok(c)) if !c.exists => setting_caption(
            "Signs the certificates of HTTPS sites. It is made with the first one, or now with Make and trust. Browsers then accept them.",
        )
        .into_element(),
        Some(Ok(c)) => setting_caption(c.name).into_element(),
    }
    });
    let controls = actions()
        .child(dynamic(move || {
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
        }))
        .child(when(exists, move || {
            ibtn_sm(icons::FOLDER, "Show file", Variant::Ghost).on_press(move || {
                if let Some(c) = untracked(shown) {
                    store.show_in_folder(PathBuf::from(c.cert));
                }
            })
        }))
        .child(when(
            move || shown().is_some() && !trusted(),
            move || {
                ibtn_sm(
                    icons::SHIELD,
                    move || if exists() { "Trust" } else { "Make and trust" },
                    Variant::Secondary,
                )
                .test_id("trust-ca")
                .disabled(move || store.busy())
                .on_press(move || {
                    store.run_job("Trust the local CA", |b, _| b.trust_ca(true));
                })
            },
        ))
        .child(when(trusted, move || {
            ibtn_sm(icons::CLOSE, "Remove trust", Variant::Secondary)
                .test_id("untrust-ca")
                .disabled(move || store.busy())
                .on_press(move || {
                    store.run_job("Remove trust in the local CA", |b, _| b.trust_ca(false));
                })
        }));

    let row = setting_item()
        .test_id("ca")
        .child(setting("Local certificate authority", about, view()))
        .child(when(exists, move || {
            dynamic(move || {
                let Some(c) = shown() else {
                    return view().into_element();
                };
                view()
                    .gap_2()
                    .children((c.trusted == Some(false)).then(|| {
                        warning(
                            "Not trusted: browsers warn about the HTTPS sites until it is."
                                .to_owned(),
                            colors::WARN,
                        )
                    }))
                    .children(c.rows.iter().map(|(label, value)| {
                        detail_row(setting_caption(*label), mono(value.clone()))
                    }))
                    .child(setting_caption(wsv_core::platform::BROWSER_TRUST_NOTE))
                    .into_element()
            })
        }));
    group("https", "HTTPS", controls, row)
}

/// wsv's own folders and files: a line each, the whole path in a tooltip.
fn locations_items(store: Store) -> View {
    let rows = signal(Vec::<(String, String)>::new());
    let backend = store.backend();
    spawn(async move {
        if let Ok(list) = blocking(move || backend.locations()).await {
            rows.set(list);
        }
    });
    view().test_id("locations").child(dynamic(move || {
        view()
            .children(rows.get().into_iter().map(|(label, path)| {
                let open = PathBuf::from(&path);
                setting_item().child(setting(
                    label,
                    path_line(path),
                    ibtn_sm(icons::FOLDER, "Show", Variant::Ghost)
                        .on_press(move || store.show_in_folder(open.clone())),
                ))
            }))
            .into_element()
    }))
}

/// A path on one line, cut in its middle; its tooltip has all of it.
fn path_line(path: String) -> View {
    view()
        .min_w(px(0.0))
        .tooltip(bubble(path.clone()).into_element())
        .child(
            mono(path)
                .number_of_lines(1)
                .text_overflow(EllipsizeMode::Middle),
        )
}

/// The one location the user picks: where new sites go.
fn document_root_item(store: Store) -> View {
    let root = signal(None::<RootInfo>);
    // Again after every job: changing the document root is one.
    effect(move || {
        store.changes.get();
        let backend = store.backend();
        spawn(async move {
            if let Ok(info) = blocking(move || backend.document_root()).await {
                root.set(info);
            }
        });
    });
    view().child(dynamic(move || match root.get() {
        Some(info) => document_root_row(store, info).into_element(),
        None => view().into_element(),
    }))
}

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
        .gap(px(2.0))
        .child(path_line(path).test_id("document-root"))
        .child(setting_caption(caption).text_color(tone));
    let controls = actions()
        .child(
            ibtn_sm(icons::FOLDER, "Show", Variant::Ghost)
                .disabled(move || !info.exists)
                .on_press(move || store.show_in_folder(open.clone())),
        )
        .children(custom.then(|| {
            ibtn_sm(icons::REFRESH, "Use default", Variant::Ghost)
                .test_id("reset-document-root")
                .disabled(move || store.busy())
                .on_press(move || {
                    store.run_job("Use the default document root", |b, _| {
                        b.set_document_root(None)
                    });
                })
        }))
        .child(
            ibtn_sm(icons::EDIT, "Change…", Variant::Secondary)
                .test_id("change-document-root")
                .disabled(move || locked || store.busy())
                .on_press(move || pick_document_root(store, start.clone())),
        );
    setting_item().child(setting("Document root", value, controls))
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
