//! The stack, one service at a time: its live state and actions, its own
//! settings (MySQL: the root password wsv uses), the files that configure
//! it, and its versions (install one from the catalog, or switch to an
//! installed one; both restart the service, as `wsv stack install/use` do).

use super::dashboard::service_card;
use crate::backend::{ConfigEntry, PasswordState};
use crate::model::{Stack, Ver, VerAction};
use crate::store::{Store, store};
use crate::ui::{
    Variant, badge, btn, card, card_header, field, heading, ibtn, icon, icons, labelled, mono,
    muted, segmented, status_pill, tab, theme as colors,
};
use nsh_core::prelude::*;
use wsv_core::ServiceKind;
use wsv_core::secrets::MYSQL_ROOT_ENV;
use wsv_core::upstream::Freshness;

/// Cards are at least this wide; the grid fits as many columns as it can.
const CARD_MIN_WIDTH: f32 = 380.0;

pub fn stack() -> impl IntoElement {
    let store = store();
    let stacks = signal(Vec::<Stack>::new());
    let error = signal(None::<String>);
    let fresh = signal(Vec::<(ServiceKind, Checked)>::new());

    // Newer releases of the service shown: asked once per visit to the
    // page (it reads the upstream's release page).
    effect(move || {
        let kind = store.focus.get();
        if untracked(|| fresh.with(|f| f.iter().any(|(k, _)| *k == kind))) {
            return;
        }
        fresh.update(|f| f.push((kind, Checked::Checking)));
        let backend = store.backend();
        spawn(async move {
            let checked = match blocking(move || backend.outdated(kind)).await {
                Ok(Ok(f)) => Checked::Done(f.into()),
                Ok(Err(e)) => Checked::Failed(e.message),
                Err(e) => Checked::Failed(e.to_string()),
            };
            fresh.update(|f| {
                if let Some(slot) = f.iter_mut().find(|(k, _)| *k == kind) {
                    slot.1 = checked;
                }
            });
        });
    });

    // Again after every job: an install changes what is installed.
    effect(move || {
        store.changes.get();
        let backend = store.backend();
        spawn(async move {
            match blocking(move || backend.versions()).await {
                Ok(Ok(list)) => {
                    stacks.set(list.iter().map(Stack::from).collect());
                    error.set(None);
                }
                Ok(Err(e)) => error.set(Some(e.message)),
                Err(e) => error.set(Some(e.to_string())),
            }
        });
    });

    view()
        .gap_6()
        .child(heading(
            "Stack",
            "Each service on its own: its state, settings, configuration files and versions.",
        ))
        .child(
            view()
                .flex_row()
                .child(segmented().children(ServiceKind::ALL.map(|k| {
                    tab(k.stack_name(), move || store.focus.get() == k)
                        .test_id(&format!("stack-{}", k.id()))
                        .on_press(move || store.focus.set(k))
                }))),
        )
        // Made again only when another service is chosen.
        .child(dynamic(move || {
            panel(store, store.focus.get(), stacks, error, fresh).into_element()
        }))
}

fn panel(
    store: Store,
    kind: ServiceKind,
    stacks: Signal<Vec<Stack>>,
    error: Signal<Option<String>>,
    fresh: Signal<Vec<(ServiceKind, Checked)>>,
) -> impl IntoElement {
    view()
        .gap_4()
        .child(
            view()
                .grid()
                .grid_template_columns(format!("repeat(auto-fit, minmax({CARD_MIN_WIDTH}px, 1fr))"))
                .gap_4()
                .child(service_card(store, kind, true))
                .children((kind == ServiceKind::Mysql).then(|| mysql_card(store)))
                .child(config_card(store, kind)),
        )
        .child(when(
            move || error.with(Option::is_some),
            move || {
                text(move || error.get().unwrap_or_default())
                    .text_sm()
                    .text_color(colors::BAD)
            },
        ))
        .child(dynamic(move || {
            match stacks.with(|list| list.iter().find(|s| s.kind == kind).cloned()) {
                Some(s) => versions_card(store, s, fresh).into_element(),
                None => view().into_element(),
            }
        }))
}

/// The files that configure the service, to open in their editor.
fn config_card(store: Store, kind: ServiceKind) -> impl IntoElement {
    let entries = signal(Vec::<ConfigEntry>::new());
    // Again after every job: an install or a switch moves them.
    effect(move || {
        store.changes.get();
        let backend = store.backend();
        spawn(async move {
            if let Ok(list) = blocking(move || backend.config_files(kind)).await {
                entries.set(list);
            }
        });
    });
    card()
        .test_id(&format!("config-{}", kind.id()))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_3()
                .child(icon(icons::SETTINGS, 14.0, colors::RING))
                .child(
                    text("Configuration")
                        .flex_1()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(colors::TEXT),
                ),
        )
        .child(dynamic(move || {
            let list = entries.get();
            if list.is_empty() {
                return muted("Nothing to configure yet: install it below first.").into_element();
            }
            view()
                .gap_3()
                .children(list.into_iter().map(|e| config_row(store, e)))
                .into_element()
        }))
        .child(view().flex_1())
        .child(
            text("Restart the service after editing a file for the change to take effect.")
                .text_xs()
                .text_color(colors::TEXT_FAINT),
        )
}

fn config_row(store: Store, e: ConfigEntry) -> View {
    let path = e.path.clone();
    let open = e.path.clone();
    // The buttons keep together at the end; a long path is cut short
    // rather than pushing one of them onto a line of its own.
    view()
        .flex_row()
        .items_center()
        .gap_3()
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .gap(px(2.0))
                .child(
                    text(e.label)
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(colors::TEXT),
                )
                .child(
                    mono(wsv_core::fsutil::posix(&e.path))
                        .text_color(colors::TEXT_FAINT)
                        .number_of_lines(1),
                ),
        )
        .child(
            view()
                .flex_row()
                .flex_shrink_0()
                .gap_2()
                .children((!e.folder).then(|| {
                    ibtn(icons::EDIT, "Open", Variant::Secondary)
                        .test_id(&format!("open-config-{}", e.label))
                        .on_press(move || store.open_file(open.clone()))
                }))
                .child(if e.folder {
                    ibtn(icons::FOLDER, "Open folder", Variant::Ghost)
                        .on_press(move || store.open_file(path.clone()))
                } else {
                    ibtn(icons::FOLDER, "Show", Variant::Ghost)
                        .on_press(move || store.show_in_folder(path.clone()))
                }),
        )
}

/// The MySQL root password wsv uses for sites (`wsv config mysql-password`):
/// store or change it (MySQL's own changes with it), or forget it.
fn mysql_card(store: Store) -> impl IntoElement {
    let state = signal(None::<PasswordState>);
    effect(move || {
        store.changes.get();
        let backend = store.backend();
        spawn(async move {
            if let Ok(s) = blocking(move || backend.password_state()).await {
                state.set(Some(s));
            }
        });
    });
    let new = signal(String::new());
    let current = signal(String::new());
    let forgetting = signal(false);
    let stored = move || state.with(|s| s.is_some_and(|s| s.stored));

    card()
        .test_id("mysql-password")
        .child(card_header(
            "PW",
            "Root password",
            "Creating, deleting and switching sites to HTTPS use it",
            dynamic(move || {
                let (label, tone) = match state.get() {
                    None => ("…", colors::IDLE),
                    Some(s) if s.env => ("From the environment", colors::OK),
                    Some(s) if s.stored => ("Stored", colors::OK),
                    Some(_) => ("Not set", colors::WARN),
                };
                status_pill(label, tone).into_element()
            }),
        ))
        .child(dynamic(move || {
            let line = match state.get() {
                Some(s) if s.env => format!(
                    "{MYSQL_ROOT_ENV} is set, and wins over a stored password. Remove it to use the one stored here."
                ),
                Some(s) if s.stored => {
                    "Kept in the Windows Credential Manager; wsv uses it by itself.".to_owned()
                }
                _ => "None is stored, so the Sites page asks for it. Store it here once instead."
                    .to_owned(),
            };
            muted(line).into_element()
        }))
        .child(
            view()
                .gap_3()
                .pt_4()
                .border_t_1()
                .border_color(colors::BORDER)
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .gap_3()
                        .child(labelled(
                            "New password",
                            field("New root password", new)
                                .masked(true)
                                .test_id("new-mysql-password"),
                        ))
                        .child(labelled(
                            "Current password (optional)",
                            field("Current root password", current)
                                .masked(true)
                                .test_id("current-mysql-password"),
                        )),
                )
                .child(
                    text(
                        "If MySQL runs, wsv checks the new password and changes MySQL's root password to it when it differs. The current one is needed only if wsv doesn't know it.",
                    )
                    .text_xs()
                    .text_color(colors::TEXT_FAINT),
                ),
        )
        .child(view().flex_1())
        .child(when(
            move || forgetting.get(),
            move || {
                view()
                    .gap_3()
                    .p_4()
                    .rounded(px(8.0))
                    .bg(colors::BAD.opacity(0.06))
                    .border_1()
                    .border_color(colors::BAD.opacity(0.28))
                    .child(
                        text("Delete the stored password? MySQL keeps its password; wsv asks for it again when a site needs it.")
                            .text_sm()
                            .text_color(colors::TEXT),
                    )
                    .child(
                        view()
                            .flex_row()
                            .gap_2()
                            .child(
                                ibtn(icons::DELETE, "Delete it", Variant::Danger)
                                    .test_id("confirm-forget-mysql-password")
                                    .disabled(move || store.busy())
                                    .on_press(move || {
                                        forgetting.set(false);
                                        store.run_job("Forget the MySQL root password", |b, _| {
                                            b.forget_mysql_password()
                                        });
                                    }),
                            )
                            .child(
                                btn("Cancel", Variant::Secondary)
                                    .on_press(move || forgetting.set(false)),
                            ),
                    )
            },
        ))
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .gap_2()
                .child(
                    ibtn(icons::LOCK, "Store password", Variant::Primary)
                        .test_id("store-mysql-password")
                        .disabled(move || store.busy() || new.with(String::is_empty))
                        .on_press(move || {
                            let pw = new.get_untracked();
                            let cur = Some(current.get_untracked()).filter(|c| !c.is_empty());
                            // Out of the fields at once: nothing secret stays on screen.
                            new.set(String::new());
                            current.set(String::new());
                            store.run_job("Store the MySQL root password", move |b, _| {
                                b.set_mysql_password(&pw, cur.as_deref())
                            });
                        }),
                )
                .child(when(stored, move || {
                    ibtn(icons::DELETE, "Forget", Variant::Ghost)
                        .test_id("forget-mysql-password")
                        .disabled(move || store.busy())
                        .on_press(move || forgetting.set(true))
                })),
        )
}

/// What the release check said about a service.
/// The parts of a [`Freshness`] the line shows.
#[derive(Clone, PartialEq)]
struct Fresh {
    installed: bool,
    install: Option<String>,
    upstream: Vec<String>,
    error: Option<String>,
}

impl From<Freshness> for Fresh {
    fn from(f: Freshness) -> Self {
        Self {
            installed: f.active.is_some(),
            install: f.install,
            upstream: f.upstream,
            error: f.error.map(|e| e.message),
        }
    }
}

#[derive(Clone, PartialEq)]
enum Checked {
    Checking,
    Done(Fresh),
    Failed(String),
}

/// One line under the Versions header: is this the newest release?
fn freshness_line(
    kind: ServiceKind,
    fresh: Signal<Vec<(ServiceKind, Checked)>>,
) -> impl IntoElement {
    dynamic(move || {
        let checked = fresh.with(|f| f.iter().find(|(k, _)| *k == kind).map(|(_, c)| c.clone()));
        let (glyph, tone, line) = match checked {
            None | Some(Checked::Checking) => (
                icons::REFRESH,
                colors::TEXT_FAINT,
                "Checking for newer releases…".to_owned(),
            ),
            Some(Checked::Failed(e)) => (
                icons::WARNING,
                colors::WARN,
                format!("Couldn't check for newer releases: {e}"),
            ),
            Some(Checked::Done(f)) => match (&f.install, f.upstream.first(), &f.error) {
                (Some(v), _, _) => (
                    icons::DOWNLOAD,
                    colors::WARN,
                    format!("{v} is available: install it below."),
                ),
                (None, Some(_), _) => (
                    icons::PACKAGE,
                    colors::RING,
                    format!(
                        "Upstream has {}, not in this wsv's catalog yet: it comes with the next wsv update (Settings).",
                        f.upstream.join(", ")
                    ),
                ),
                (None, None, Some(e)) => (
                    icons::WARNING,
                    colors::WARN,
                    format!("Couldn't check upstream: {e}"),
                ),
                (None, None, None) if !f.installed => (
                    icons::PACKAGE,
                    colors::TEXT_FAINT,
                    "Not installed: install the newest release below.".to_owned(),
                ),
                (None, None, None) => (
                    icons::CHECK,
                    colors::OK,
                    "Up to date: the newest release.".to_owned(),
                ),
            },
        };
        view()
            .flex_row()
            .items_center()
            .gap_2()
            .test_id(&format!("freshness-{}", kind.id()))
            .child(icon(glyph, 13.0, tone))
            .child(text(line).flex_1().text_sm().text_color(colors::TEXT_MUTED))
            .into_element()
    })
}

fn versions_card(
    store: Store,
    stack: Stack,
    fresh: Signal<Vec<(ServiceKind, Checked)>>,
) -> impl IntoElement {
    let kind = stack.kind;
    let caption = if kind == ServiceKind::Php {
        "Install switches to it; Install only adds a version sites can be pinned to."
    } else {
        "Install or Activate switches to that version; the service restarts."
    };
    card()
        .test_id(&format!("versions-{}", kind.id()))
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_3()
                .child(icon(icons::PACKAGE, 14.0, colors::RING))
                .child(
                    view()
                        .flex_1()
                        .min_w(px(160.0))
                        .gap(px(2.0))
                        .child(
                            text("Versions")
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(colors::TEXT),
                        )
                        .child(text(caption).text_xs().text_color(colors::TEXT_MUTED)),
                )
                .child(
                    mono(stack.base_path.clone())
                        .text_color(colors::TEXT_FAINT)
                        .number_of_lines(1),
                )
                .child(badge(
                    format!("active: {}", stack.active),
                    match stack.active.as_str() {
                        "none" => colors::IDLE,
                        a if a.starts_with("unknown") => colors::WARN,
                        _ => colors::OK,
                    },
                )),
        )
        .child(freshness_line(kind, fresh))
        // The rows in a list of their own: the card's gap would otherwise
        // sit between them, below each row's content, so the content
        // looked high between the lines.
        .child(
            view().gap_1().children(
                stack
                    .versions
                    .into_iter()
                    .map(move |v| version_row(store, kind, v)),
            ),
        )
}

/// Every row is this tall, whatever its action (a button, a badge, none),
/// so the rows are evenly spaced.
const ROW_HEIGHT: f32 = 48.0;
/// The action's column: buttons and badges line up on the right.
const ACTION_WIDTH: f32 = 116.0;

fn version_row(store: Store, kind: ServiceKind, v: Ver) -> impl IntoElement {
    let action = v.action();
    let version = v.version.clone();
    let tags = v.tags();
    let slot = view()
        .w(px(ACTION_WIDTH))
        .flex_row()
        .items_center()
        .justify_end();
    let row = view()
        .h(px(ROW_HEIGHT))
        .px_3()
        .flex_row()
        .items_center()
        .gap_3()
        .rounded(px(6.0));
    // The active version is raised; the others are plain rows that light
    // up under the pointer.
    let row = if v.active {
        row.bg(colors::RAISED)
    } else {
        row.transition().hover(|s| s.bg(colors::SURFACE_HOVER))
    };
    row.child(icon(
        if v.active {
            icons::CHECK
        } else if v.installed {
            icons::PACKAGE
        } else {
            icons::DOWNLOAD
        },
        13.0,
        if v.active {
            colors::OK
        } else if v.installed {
            colors::TEXT_MUTED
        } else {
            colors::TEXT_FAINT
        },
    ))
    .child(
        text(v.version.clone())
            .w(px(110.0))
            .text_sm()
            .tabular_nums()
            .font_weight(if v.active {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::MEDIUM
            })
            .text_color(colors::TEXT),
    )
    .child(muted(tags).flex_1().number_of_lines(1))
    // PHP: download a version without activating it, for sites pinned to it.
    .child(when(
        move || kind == ServiceKind::Php && action == Some(VerAction::Install),
        {
            let version = version.clone();
            move || {
                let v = version.clone();
                ibtn(icons::DOWNLOAD, "Install only", Variant::Secondary)
                    .test_id(&format!("install-only-php-{v}"))
                    .disabled(move || store.busy())
                    .on_press(move || {
                        let v = v.clone();
                        store.run_job(format!("Install PHP {v} (not active)"), move |b, r| {
                            b.install_only(ServiceKind::Php, &v, r)
                        });
                    })
            }
        },
    ))
    .child(slot.child(match action {
        None if v.active => badge("Active", colors::OK).into_element(),
        None => view().into_element(),
        Some(a) => {
            let (label, glyph, variant) = match a {
                VerAction::Install => ("Install", icons::DOWNLOAD, Variant::Primary),
                VerAction::Activate => ("Activate", icons::SWITCH, Variant::Secondary),
            };
            ibtn(glyph, label, variant)
                .test_id(&format!(
                    "{}-{}-{}",
                    label.to_lowercase(),
                    kind.id(),
                    version
                ))
                .disabled(move || store.busy())
                .on_press(move || {
                    let v = version.clone();
                    match a {
                        VerAction::Install => store
                            .run_job(format!("Install {} {v}", kind.stack_name()), move |b, r| {
                                b.install(kind, &v, r)
                            }),
                        VerAction::Activate => store.run_job(
                            format!("Switch {} to {v}", kind.stack_name()),
                            move |b, r| b.use_version(kind, &v, r),
                        ),
                    }
                })
                .into_element()
        }
    }))
}
