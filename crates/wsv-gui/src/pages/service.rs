//! One service: its header (state, folder, the actions on it), then its
//! versions (install one from the catalog, or switch to an installed one;
//! both restart the service, as `wsv stack install/use` do), its state,
//! its own settings (MySQL: the root password wsv uses) and the files that
//! configure it.

use crate::backend::{Action, ConfigEntry, PasswordState};
use crate::model::{Stack, Svc, Ver, VerAction, yields};
use crate::shell::{self, header, page, service_tone};
use crate::store::{Store, Subject, store};
use crate::ui::theme::{self as colors, size};
use crate::ui::{
    Variant, btn, btn_sm, card_head, field, ibtn, ibtn_sm, icon, icon_btn, icons, kv_row, labelled,
    mono, muted, panel, pill, status_pill, tile,
};
use nsh_core::prelude::*;
use wsv_core::ServiceKind;
use wsv_core::install::UpgradeWarning;
use wsv_core::secrets::MYSQL_ROOT_ENV;
use wsv_core::upstream::Freshness;

pub fn service(kind: ServiceKind) -> impl IntoElement {
    let store = store();
    let stack = signal(None::<Stack>);
    let error = signal(None::<String>);
    let fresh = signal(None::<Checked>);
    let asking = signal(None::<Asking>);

    // Newer releases: asked once per visit (it reads the upstream's page).
    {
        let backend = store.backend();
        spawn(async move {
            let checked = match blocking(move || backend.outdated(kind)).await {
                Ok(Ok(f)) => Checked::Done(f.into()),
                Ok(Err(e)) => Checked::Failed(e.message),
                Err(e) => Checked::Failed(e.to_string()),
            };
            fresh.set(Some(checked));
        });
    }
    // Again after every job: an install changes what is installed.
    effect(move || {
        store.changes.get();
        let backend = store.backend();
        spawn(async move {
            match blocking(move || backend.versions()).await {
                Ok(Ok(list)) => {
                    stack.set(list.iter().map(Stack::from).find(|s| s.kind == kind));
                    error.set(None);
                }
                Ok(Err(e)) => error.set(Some(e.message)),
                Err(e) => error.set(Some(e.to_string())),
            }
        });
    });

    let svc = computed(move || store.service(kind));
    let body = view()
        .gap(px(size::COL_GAP))
        .child(when(
            move || error.with(Option::is_some),
            move || {
                text(move || error.get().unwrap_or_default())
                    .text_size(px(13.0))
                    .text_color(colors::BAD)
            },
        ))
        .child(shell::columns(
            size::DETAIL_COLUMNS,
            shell::stack().child(dynamic(move || match stack.get() {
                Some(s) => versions_card(store, s, fresh, asking).into_element(),
                None => panel()
                    .child(card_head("Versions", view()))
                    .child(view().p(px(16.0)).child(muted("Reading the versions…")))
                    .into_element(),
            })),
            shell::stack()
                .child(state_card(store, kind, svc))
                .children((kind == ServiceKind::Mysql).then(|| mysql_card(store)))
                .child(config_card(store, kind)),
        ));
    page(
        header(
            header_left(store, kind, svc),
            header_right(store, kind, svc, stack),
        ),
        shell::body(size::DETAIL_MAX, body),
    )
}

fn header_left(store: Store, kind: ServiceKind, svc: Memo<Option<Svc>>) -> View {
    view()
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .min_w(px(0.0))
        .child(tile(kind, 26.0))
        .child(shell::title(kind.display_name()))
        .child(dynamic(move || {
            let (label, tone) = svc.with(|s| match s {
                None => ("Checking…", colors::IDLE),
                Some(s) if store.services.with(|l| yields(s, l)) => {
                    ("Yields to Valkey", colors::IDLE)
                }
                Some(s) => (
                    s.state_label(),
                    service_tone(s.state, s.installed, !s.issues.is_empty()),
                ),
            });
            status_pill(label, tone)
                .test_id("service-state")
                .into_element()
        }))
        .child(when(shell::wide, move || {
            mono(move || svc.with(|s| s.as_ref().map(|s| s.path.clone()).unwrap_or_default()))
                .min_w(px(0.0))
                .number_of_lines(1)
                .text_color(colors::TEXT_FAINT)
        }))
}

fn header_right(
    store: Store,
    kind: ServiceKind,
    svc: Memo<Option<Svc>>,
    stack: Signal<Option<Stack>>,
) -> impl IntoElement {
    let id = kind.id();
    dynamic(move || {
        let (installed, running, url) = svc.with(|s| {
            s.as_ref().map_or((true, false, None), |s| {
                (s.installed, s.running(), s.url.clone())
            })
        });
        let row = view().flex_row().items_center().gap(px(8.0));
        if !installed {
            // The catalog's default release, as `wsv stack install`.
            let newest = stack.with(|s| {
                s.as_ref()
                    .and_then(|s| s.versions.iter().find(|v| v.default))
                    .map(|v| v.version.clone())
            });
            return row
                .child(
                    ibtn(
                        icons::DOWNLOAD,
                        newest
                            .clone()
                            .map_or_else(|| "Install".to_owned(), |v| format!("Install {v}")),
                        Variant::Primary,
                    )
                    .test_id("header-primary")
                    .disabled({
                        let none = newest.is_none();
                        move || store.busy() || none
                    })
                    .on_press({
                        let newest = newest.clone();
                        move || {
                            if let Some(v) = newest.clone() {
                                install(store, kind, v);
                            }
                        }
                    }),
                )
                .into_element();
        }
        if !running {
            return row
                .child(
                    ibtn(icons::PLAY, "Start", Variant::Primary)
                        .test_id("header-primary")
                        .disabled(move || store.busy())
                        .on_press(move || store.act(kind, Action::Start)),
                )
                .into_element();
        }
        row.children(url.map(|url| {
            ibtn(icons::OPEN, "Open", Variant::Ghost)
                .test_id(&format!("open-{id}"))
                .on_press(move || store.open_link(url.clone()))
        }))
        .child(
            ibtn(icons::REFRESH, "Restart", Variant::Secondary)
                .test_id(&format!("restart-{id}"))
                .disabled(move || store.busy())
                .on_press(move || store.act(kind, Action::Restart)),
        )
        .child(
            ibtn(icons::STOP, "Stop", Variant::Secondary)
                .test_id(&format!("stop-{id}"))
                .disabled(move || store.busy())
                .on_press(move || store.act(kind, Action::Stop)),
        )
        .into_element()
    })
}

fn install(store: Store, kind: ServiceKind, v: String) {
    store.run_job_on(
        Subject::Service(kind),
        format!("Install {} {v}", kind.stack_name()),
        move |b, r| b.install(kind, &v, r),
    );
}

/// What pressing a version's button does, once agreed to.
fn switch(store: Store, kind: ServiceKind, v: String, action: VerAction) {
    match action {
        VerAction::Install => install(store, kind, v),
        VerAction::Activate => store.run_job_on(
            Subject::Service(kind),
            format!("Switch {} to {v}", kind.stack_name()),
            move |b, r| b.use_version(kind, &v, r),
        ),
    }
}

/// Its live state: what runs, where, what is wrong.
fn state_card(store: Store, kind: ServiceKind, svc: Memo<Option<Svc>>) -> impl IntoElement {
    let id = kind.id();
    panel()
        .test_id(id)
        .child(card_head(
            "State",
            ibtn_sm(icons::DOCUMENT, "Logs", Variant::Ghost)
                .test_id(&format!("logs-of-{id}"))
                .on_press(move || store.open_logs(kind)),
        ))
        .child(dynamic(move || {
            let Some(s) = svc.get() else {
                return view().p(px(16.0)).child(muted("Checking…")).into_element();
            };
            let mut rows: Vec<(String, String)> = Vec::new();
            if !s.installed {
                rows.push(("Installed".into(), "no".into()));
            }
            if let Some(v) = &s.version {
                rows.push(("Version".into(), v.clone()));
            }
            let summary = s.summary();
            if !summary.is_empty() {
                rows.push(("Running".into(), summary));
            }
            rows.extend(s.details.iter().cloned());
            for (php, state) in &s.pools {
                rows.push((format!("PHP {php}"), format!("{state:?}").to_lowercase()));
            }
            view()
                .children(s.issues.iter().map(|line| {
                    view()
                        .flex_row()
                        .items_start()
                        .gap(px(8.0))
                        .px(px(16.0))
                        .py(px(12.0))
                        .border_b_1()
                        .border_color(colors::BORDER)
                        .child(icon(icons::WARNING, 12.0, colors::WARN).pt(px(3.0)))
                        .child(
                            text(line.clone())
                                .flex_1()
                                .text_size(px(13.0))
                                .text_color(colors::WARN),
                        )
                }))
                .children(rows.into_iter().enumerate().map(|(i, (k, v))| {
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(12.0))
                        .px(px(16.0))
                        .py(px(11.0))
                        .style_when(
                            move || i > 0,
                            |s| s.border_t_1().border_color(colors::BORDER),
                        )
                        .child(
                            text(k)
                                .w(px(120.0))
                                .flex_shrink_0()
                                .text_size(px(13.0))
                                .text_color(colors::TEXT_MUTED),
                        )
                        .child(mono(v).flex_1().min_w(px(0.0)).text_color(colors::TEXT))
                }))
                .into_element()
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
    panel()
        .test_id(&format!("config-{}", kind.id()))
        .child(card_head("Configuration", view()))
        .child(dynamic(move || {
            let list = entries.get();
            if list.is_empty() {
                return view()
                    .p(px(16.0))
                    .child(muted("Nothing to configure yet: install it first."))
                    .into_element();
            }
            view()
                .children(
                    list.into_iter()
                        .enumerate()
                        .map(|(i, e)| config_row(store, e, i == 0)),
                )
                .into_element()
        }))
        .child(
            view()
                .px(px(16.0))
                .py(px(10.0))
                .border_t_1()
                .border_color(colors::BORDER)
                .child(
                    text("Restart the service after editing a file for the change to take effect.")
                        .text_size(px(12.0))
                        .text_color(colors::TEXT_FAINT),
                ),
        )
}

fn config_row(store: Store, e: ConfigEntry, first: bool) -> impl IntoElement {
    let path = e.path.clone();
    let open = e.path.clone();
    kv_row(
        first,
        e.label,
        mono(wsv_core::fsutil::posix(&e.path))
            .number_of_lines(1)
            .text_color(colors::TEXT_FAINT),
        view()
            .flex_row()
            .gap(px(2.0))
            .children((!e.folder).then(|| {
                btn_sm("Open", Variant::Secondary)
                    .test_id(&format!("open-config-{}", e.label))
                    .on_press(move || store.open_file(open.clone()))
            }))
            .child(if e.folder {
                icon_btn(icons::FOLDER, "Open folder", move |b| {
                    b.on_press(move || store.open_file(path.clone()))
                })
            } else {
                icon_btn(icons::FOLDER, "Show in folder", move |b| {
                    b.on_press(move || store.show_in_folder(path.clone()))
                })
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

    panel()
        .test_id("mysql-password")
        .child(card_head(
            "Root password",
            dynamic(move || {
                let (label, tone) = match state.get() {
                    None => ("…", colors::IDLE),
                    Some(s) if s.env => ("From the environment", colors::OK),
                    Some(s) if s.stored => ("Stored", colors::OK),
                    Some(_) => ("Not set", colors::WARN),
                };
                pill(label, tone).into_element()
            }),
        ))
        .child(
            view()
                .p(px(16.0))
                .gap(px(14.0))
                .child(dynamic(move || {
                    let line = match state.get() {
                        Some(s) if s.env => format!(
                            "{MYSQL_ROOT_ENV} is set, and wins over a stored password. Remove it to use the one stored here."
                        ),
                        Some(s) if s.stored => {
                            "Kept in the Windows Credential Manager; creating, deleting and switching sites to HTTPS use it.".to_owned()
                        }
                        _ => "None is stored, so a site's page asks for it. Store it here once instead."
                            .to_owned(),
                    };
                    muted(line).into_element()
                }))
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
                    .text_size(px(12.0))
                    .text_color(colors::TEXT_FAINT),
                )
                .child(when(
                    move || forgetting.get(),
                    move || {
                        view()
                            .gap_3()
                            .p(px(14.0))
                            .rounded(px(size::BUTTON_RADIUS))
                            .border_1()
                            .border_color(colors::BAD.opacity(size::TINT_LINE))
                            .child(
                                text("Delete the stored password? MySQL keeps its password; wsv asks for it again when a site needs it.")
                                    .text_size(px(13.0))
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
                            ibtn(icons::LOCK, "Store password", Variant::Secondary)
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
                ),
        )
}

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

/// What the release check said.
#[derive(Clone, PartialEq)]
enum Checked {
    Done(Fresh),
    Failed(String),
}

/// One line under the Versions header: is this the newest release?
fn freshness_line(
    kind: ServiceKind,
    fresh: Signal<Option<Checked>>,
    installed: Vec<String>,
) -> impl IntoElement {
    dynamic(move || {
        let (glyph, tone, line) = match fresh.get() {
            None => (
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
                // Newer than the active one, and already here.
                (Some(v), _, _) if installed.contains(v) => (
                    icons::DOWNLOAD,
                    colors::WARN,
                    format!("{v} is installed: activate it below."),
                ),
                (Some(v), _, _) => (
                    icons::DOWNLOAD,
                    colors::WARN,
                    format!("{v} is available: install it below."),
                ),
                (None, Some(_), _) => (
                    icons::PACKAGE,
                    colors::ACCENT_TEXT,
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
            .px(px(16.0))
            .py(px(10.0))
            .border_b_1()
            .border_color(colors::BORDER)
            .test_id(&format!("freshness-{}", kind.id()))
            .child(icon(glyph, 12.0, tone))
            .child(
                text(line)
                    .flex_1()
                    .text_size(px(12.5))
                    .text_color(colors::TEXT_MUTED),
            )
            .into_element()
    })
}

/// A switch that can't be undone (MySQL 8.4 to 9.7), waiting for a yes.
#[derive(Clone, PartialEq)]
struct Asking {
    warning: UpgradeWarning,
    action: VerAction,
}

/// The question before such a switch, with the command that backs up first.
fn upgrade_question(
    store: Store,
    kind: ServiceKind,
    asking: Signal<Option<Asking>>,
) -> impl IntoElement {
    dynamic(move || {
        let Some(Asking { warning: w, action }) = asking.get() else {
            return view().into_element();
        };
        let to = w.to.clone();
        view()
            .p(px(16.0))
            .border_b_1()
            .border_color(colors::BORDER)
            .child(
                view()
                    .test_id("upgrade-question")
                    .gap_3()
                    .p(px(14.0))
                    .rounded(px(size::BUTTON_RADIUS))
                    .border_1()
                    .border_color(colors::BAD.opacity(size::TINT_LINE))
                    .child(text(w.title()).text_size(px(13.0)).text_color(colors::TEXT))
                    .children(w.points.iter().map(|p| muted(p.clone())))
                    .child(muted("Back up first, while MySQL runs:"))
                    .child(shell::copy_well(
                        store,
                        w.backup_command.clone(),
                        w.backup_command.clone(),
                        "Backup command",
                    ))
                    .child(
                        view()
                            .flex_row()
                            .gap_2()
                            .child(
                                btn(format!("Switch to {to}"), Variant::Danger)
                                    .test_id("confirm-upgrade")
                                    .disabled(move || store.busy())
                                    .on_press(move || {
                                        asking.set(None);
                                        switch(store, kind, to.clone(), action);
                                    }),
                            )
                            .child(
                                btn("Cancel", Variant::Secondary)
                                    .test_id("cancel-upgrade")
                                    .on_press(move || asking.set(None)),
                            ),
                    ),
            )
            .into_element()
    })
}

fn versions_card(
    store: Store,
    stack: Stack,
    fresh: Signal<Option<Checked>>,
    asking: Signal<Option<Asking>>,
) -> impl IntoElement {
    let kind = stack.kind;
    let caption = if kind == ServiceKind::Php {
        "Install switches to it; Install only adds a version sites can be pinned to."
    } else {
        "Install or Activate switches to that version; the service restarts."
    };
    panel()
        .test_id(&format!("versions-{}", kind.id()))
        .child(card_head(
            "Versions",
            mono(stack.base_path.clone())
                .number_of_lines(1)
                .text_size(px(12.0))
                .text_color(colors::TEXT_FAINT),
        ))
        .child(freshness_line(
            kind,
            fresh,
            stack
                .versions
                .iter()
                .filter(|v| v.installed)
                .map(|v| v.version.clone())
                .collect(),
        ))
        .child(upgrade_question(store, kind, asking))
        .children(
            stack
                .versions
                .into_iter()
                .enumerate()
                .map(move |(i, v)| version_row(store, kind, v, i == 0, asking)),
        )
        .child(
            view()
                .px(px(16.0))
                .py(px(10.0))
                .border_t_1()
                .border_color(colors::BORDER)
                .child(
                    text(caption)
                        .text_size(px(12.0))
                        .text_color(colors::TEXT_FAINT),
                ),
        )
}

fn version_row(
    store: Store,
    kind: ServiceKind,
    v: Ver,
    first: bool,
    asking: Signal<Option<Asking>>,
) -> impl IntoElement {
    let action = v.action();
    let version = v.version.clone();
    let tags = v.tags();
    let row = view()
        .min_h(px(48.0))
        .px(px(16.0))
        .flex_row()
        .items_center()
        .gap(px(12.0))
        .hover(|s| s.bg(colors::SURFACE_HOVER));
    let row = if first {
        row
    } else {
        row.border_t_1().border_color(colors::BORDER)
    };
    row.child(if v.active {
        crate::ui::dot(colors::OK).into_element()
    } else if v.installed {
        crate::ui::dot(colors::IDLE).into_element()
    } else {
        crate::ui::ring_dot(colors::IDLE).into_element()
    })
    .child(
        mono(v.version.clone())
            .w(px(110.0))
            .flex_shrink_0()
            .text_size(px(13.0))
            .text_color(if v.installed {
                colors::TEXT
            } else {
                colors::TEXT_MUTED
            }),
    )
    .child(
        text(tags)
            .flex_1()
            .min_w(px(0.0))
            .number_of_lines(1)
            .text_size(px(12.5))
            .text_color(colors::TEXT_FAINT),
    )
    // PHP: download a version without activating it, for sites pinned to it.
    .children(
        (kind == ServiceKind::Php && action == Some(VerAction::Install)).then(|| {
            let v = version.clone();
            btn_sm("Install only", Variant::Ghost)
                .test_id(&format!("install-only-php-{v}"))
                .disabled(move || store.busy())
                .on_press(move || {
                    let v = v.clone();
                    store.run_job_on(
                        Subject::Service(kind),
                        format!("Install PHP {v} (not active)"),
                        move |b, r| b.install_only(ServiceKind::Php, &v, r),
                    );
                })
        }),
    )
    .child(
        view()
            .w(px(96.0))
            .flex_row()
            .justify_end()
            .child(match action {
                None if v.active => pill("Active", colors::OK).into_element(),
                None => view().into_element(),
                Some(a) => {
                    let label = match a {
                        VerAction::Install => "Install",
                        VerAction::Activate => "Activate",
                    };
                    btn_sm(label, Variant::Secondary)
                        .test_id(&format!(
                            "{}-{}-{}",
                            label.to_lowercase(),
                            kind.id(),
                            version
                        ))
                        .disabled(move || store.busy())
                        .on_press(move || {
                            let v = version.clone();
                            // Only file reads (the marker, my.ini).
                            match store.backend().upgrade_warning(kind, &v) {
                                Some(warning) => asking.set(Some(Asking { warning, action: a })),
                                None => switch(store, kind, v, a),
                            }
                        })
                        .into_element()
                }
            }),
    )
}
