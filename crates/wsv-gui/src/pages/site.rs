//! One site: its header (state, address, WP Admin, Open site and a menu of
//! the rest), its settings (PHP, HTTPS), what serves it, its details
//! (`wsv site info`) and deleting it.

use super::overview::more_trigger;
use super::sites::{Password, field_note, password_card, php_meaning, php_tabs};
use crate::model::{Site, SiteInfo, site_state};
use crate::shell::{self, admin_url, header, page, service_dot, site_tone};
use crate::store::{Page, Store, Subject, store};
use crate::ui::theme::{self as colors, size};
use crate::ui::{
    Variant, btn, btn_sm, card_head, check, ibtn, icon_btn, icons, kv_row, mono, muted, panel,
    status_pill, tag, toggle, well,
};
use nsh_base::menu;
use nsh_core::prelude::*;
use std::path::PathBuf;
use wsv_core::ServiceKind;
use wsv_core::service::php_pool::Minor;
use wsv_core::site;

const WORDPRESS: &str = "WordPress";

pub fn site(name: String) -> impl IntoElement {
    let store = store();
    let site = {
        let name = name.clone();
        computed(move || store.site(&name))
    };
    // Its details, read when the page opens and after every job.
    let info = signal(None::<Result<SiteInfo, String>>);
    effect({
        let name = name.clone();
        move || {
            store.changes.get();
            let backend = store.backend();
            let name = name.clone();
            spawn(async move {
                if let Ok(r) = blocking(move || backend.site_info(&name)).await {
                    info.set(Some(
                        r.as_ref()
                            .map(SiteInfo::from)
                            .map_err(|e| e.message.clone()),
                    ));
                }
            });
        }
    });
    let deleting = signal(false);

    let body = view()
        .gap(px(size::COL_GAP))
        .child(login_card(store, name.clone()))
        .child(when(
            move || store.needs_password(),
            move || password_card(store),
        ))
        .child(shell::columns(
            size::DETAIL_COLUMNS,
            shell::stack()
                .child(site_card(store, site, info))
                .child(details_card(store, name.clone(), info)),
            shell::stack()
                .child(served_by(store, site))
                .child(delete_card(store, site, deleting)),
        ));
    page(
        header(
            header_left(store, name.clone(), site),
            header_right(store, name, site, deleting),
        ),
        shell::body(size::DETAIL_MAX, body),
    )
}

/// The admin login of a site just made with a generated password: here until
/// the user has saved it, as wsv doesn't store it.
fn login_card(store: Store, name: String) -> impl IntoElement {
    let login = {
        let name = name.clone();
        computed(move || {
            store
                .logins
                .with(|l| l.iter().find(|(n, _)| *n == name).map(|(_, l)| l.clone()))
        })
    };
    let field = move |label: &'static str, value: String, what: &'static str, id: &str| {
        view()
            .flex_1()
            .min_w(px(0.0))
            .child(muted(label))
            .child(shell::copy_well(store, value.clone(), value, what).test_id(id))
    };
    dynamic(move || {
        let Some(l) = login.get() else {
            return view().into_element();
        };
        let name = name.clone();
        panel()
            .test_id("new-login")
            .border_color(colors::ACCENT_LINE)
            .p(px(16.0))
            .gap(px(12.0))
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .gap(px(12.0))
                    .child(
                        view()
                            .flex_1()
                            .min_w(px(0.0))
                            .gap(px(2.0))
                            .child(
                                text("Save the WordPress admin password")
                                    .text_size(px(14.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(colors::TEXT),
                            )
                            .child(muted(
                                "wsv doesn't store it: it's gone once you confirm or quit wsv.",
                            )),
                    )
                    .child(
                        btn("I've saved it", Variant::Secondary)
                            .test_id("login-saved")
                            .on_press(move || store.forget_login(&name)),
                    ),
            )
            .child(
                view()
                    .flex_row()
                    .gap(px(12.0))
                    .child(field("Username", l.user, "The username", "new-user"))
                    .child(field(
                        "Password",
                        l.password,
                        "The password",
                        "new-password",
                    )),
            )
            .into_element()
    })
}

fn header_left(store: Store, name: String, site: Memo<Option<Site>>) -> View {
    view()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .min_w(px(0.0))
        .child(
            nsh_base::button()
                .test_id("crumb-sites")
                .on_press(move || store.open(Page::Overview))
                .child(
                    text("Sites /")
                        .text_size(px(size::HEADER_TITLE))
                        .text_color(colors::TEXT_FAINT)
                        .hover(|s| s.text_color(colors::TEXT_MUTED)),
                ),
        )
        .child(shell::title(name))
        .child(dynamic(move || {
            let state = site.with(|s| {
                s.as_ref()
                    .map(|s| store.services.with(|l| site_state(s, l)))
            });
            match state {
                Some(st) => status_pill(st.label(), site_tone(&st))
                    .test_id("site-state")
                    .into_element(),
                None => view().into_element(),
            }
        }))
        .child(when(shell::wide, move || {
            mono(move || site.with(|s| s.as_ref().map(|s| s.url.clone()).unwrap_or_default()))
                .number_of_lines(1)
                .min_w(px(0.0))
                .text_color(colors::TEXT_FAINT)
        }))
}

fn url_of(site: Memo<Option<Site>>) -> Option<String> {
    site.with(|s| s.as_ref().map(|s| s.url.clone()))
}

fn is_wordpress(site: Memo<Option<Site>>) -> bool {
    site.with(|s| s.as_ref().is_some_and(|s| s.kind == WORDPRESS))
}

fn header_right(
    store: Store,
    name: String,
    site: Memo<Option<Site>>,
    deleting: Signal<bool>,
) -> View {
    let open = move || {
        if let Some(url) = url_of(site) {
            store.open_link(url);
        }
    };
    let admin = move || {
        if let Some(url) = url_of(site) {
            store.open_link(admin_url(&url));
        }
    };
    let folder = move || site.with(|s| s.as_ref().map(|s| PathBuf::from(&s.path)));
    let db = site::db_names(&name);
    let credentials = format!("database {} · user {}", db.0, db.1);
    let logs_kind = ServiceKind::Nginx;
    view()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .child(when(
            move || is_wordpress(site) && shell::wide(),
            move || {
                ibtn(icons::ADMIN, "WP Admin", Variant::Ghost)
                    .test_id("wp-admin")
                    .on_press(admin)
            },
        ))
        .child(
            ibtn(icons::OPEN, "Open site", Variant::Primary)
                .test_id("header-primary")
                .on_press(open),
        )
        .child(
            menu()
                .trigger(more_trigger("site-menu"))
                .popup_style(shell::menu_style)
                .align(nsh_core::prelude::Align::End)
                .child(shell::menu_entry(
                    "site-menu-open",
                    "Open site",
                    Some("Ctrl O"),
                    false,
                    open,
                ))
                .child(shell::menu_entry(
                    "site-menu-admin",
                    "WP Admin",
                    Some("Ctrl Shift O"),
                    false,
                    admin,
                ))
                .child(shell::menu_entry(
                    "site-menu-vscode",
                    "Open in VS Code",
                    None,
                    false,
                    move || {
                        if let Some(p) = folder() {
                            store.open_in_editor(p);
                        }
                    },
                ))
                .child(shell::menu_entry(
                    "site-menu-folder",
                    "Open folder",
                    None,
                    false,
                    move || {
                        if let Some(p) = folder() {
                            store.open_file(p);
                        }
                    },
                ))
                .child(shell::menu_entry(
                    "site-menu-db",
                    "Copy database credentials",
                    None,
                    false,
                    move || store.copy(credentials.clone(), "The database credentials"),
                ))
                .child(shell::menu_line())
                .child(shell::menu_entry(
                    "site-menu-logs",
                    "Site logs",
                    None,
                    false,
                    move || store.open_logs(logs_kind),
                ))
                .child(shell::menu_entry(
                    "site-menu-delete",
                    "Delete site…",
                    None,
                    true,
                    move || deleting.set(true),
                )),
        )
}

/// The value of `label` in the site's details.
fn info_value(info: Signal<Option<Result<SiteInfo, String>>>, label: &str) -> Option<String> {
    info.with(|i| {
        i.as_ref()
            .and_then(|r| r.as_ref().ok())
            .and_then(|i| i.rows.iter().find(|(l, _)| *l == label))
            .map(|(_, v)| v.clone())
    })
}

/// Its address, folder, database, PHP version, HTTPS and file access.
fn site_card(
    store: Store,
    site: Memo<Option<Site>>,
    info: Signal<Option<Result<SiteInfo, String>>>,
) -> impl IntoElement {
    let password = Password::of(store);
    panel()
        .test_id("site-card")
        .child(card_head(
            "Site",
            dynamic(move || {
                let kind = site.with(|s| s.as_ref().map_or("", |s| s.kind));
                tag(kind).into_element()
            }),
        ))
        .child(dynamic(move || {
            let Some(s) = site.get() else {
                return view().into_element();
            };
            let name = s.name.clone();
            let url = s.url.clone();
            let path = PathBuf::from(&s.path);
            let (db, user) = site::db_names(&name);
            let missing = s.missing;
            let https = s.https;
            view()
                .child(kv_row(
                    true,
                    "Address",
                    mono(url.clone())
                        .number_of_lines(1)
                        .text_color(colors::TEXT),
                    icon_btn(icons::COPY, "Copy address", move |b| {
                        b.test_id("copy-address")
                            .on_press(move || store.copy(url.clone(), "The address"))
                    }),
                ))
                .child(kv_row(
                    false,
                    "Folder",
                    mono(if missing {
                        format!("{} (missing)", s.path)
                    } else {
                        s.path.clone()
                    })
                    .number_of_lines(1)
                    .text_color(if missing {
                        colors::WARN
                    } else {
                        colors::TEXT
                    }),
                    btn_sm("Open", Variant::Secondary)
                        .test_id("open-folder")
                        .disabled(move || missing)
                        .on_press(move || store.open_file(path.clone())),
                ))
                .child(kv_row(
                    false,
                    "Database",
                    mono(format!("{db} · user {user}"))
                        .number_of_lines(1)
                        .text_color(colors::TEXT),
                    icon_btn(icons::COPY, "Copy database credentials", move |b| {
                        let line = format!("database {db} · user {user}");
                        b.test_id("copy-database").on_press(move || {
                            store.copy(line.clone(), "The database credentials");
                        })
                    }),
                ))
                .child(php_row(store, &s))
                .child(kv_row(
                    false,
                    "HTTPS",
                    muted(if https {
                        "On: certified by wsv's local CA"
                    } else {
                        "Off: plain http://"
                    }),
                    toggle(
                        move || https,
                        "HTTPS",
                        move |b| {
                            let name = name.clone();
                            b.test_id(&format!("https-{name}"))
                                .disabled(move || store.busy() || missing)
                                .on_press(move || {
                                    let name = name.clone();
                                    let on = !https;
                                    let pw = password.given();
                                    let state = if on { "on" } else { "off" };
                                    store.run_job_on(
                                        Subject::Site(name.clone()),
                                        format!("HTTPS {state} for {name}"),
                                        move |b, r| b.set_https(&name, on, pw.as_deref(), r),
                                    );
                                })
                        },
                    ),
                ))
                .child(kv_row(
                    false,
                    "Access",
                    muted(move || {
                        info_value(info, "File access").unwrap_or_else(|| "…".to_owned())
                    }),
                    view(),
                ))
                .into_element()
        }))
}

/// Its PHP version, switched as soon as one is pressed (reversible, so no
/// question first).
fn php_row(store: Store, s: &Site) -> impl IntoElement {
    let name = s.name.clone();
    let pinned: Option<Minor> = s.php.as_deref().and_then(Minor::parse);
    let missing = s.missing;
    let choices = store.sites.with(|l| l.php.clone());
    let pick = {
        let name = name.clone();
        move |p: Option<Minor>| {
            if p == pinned || missing {
                return;
            }
            let name = name.clone();
            let what = p.map_or_else(
                || "the active PHP version".to_owned(),
                |m| format!("PHP {m}"),
            );
            store.run_job_on(
                Subject::Site(name.clone()),
                format!("Switch {name} to {what}"),
                move |b, r| b.set_php(&name, p, r),
            );
        }
    };
    kv_row(
        false,
        "PHP",
        view()
            .test_id(&format!("php-panel-{name}"))
            .gap(px(6.0))
            .child(php_tabs(
                &choices,
                move || pinned,
                &format!("site-php-{name}-"),
                pick,
            ))
            .child(field_note(
                php_meaning(&choices, pinned),
                colors::TEXT_FAINT,
            )),
        view(),
    )
}

/// The services a site needs, each with its state and links.
fn served_by(store: Store, site: Memo<Option<Site>>) -> impl IntoElement {
    panel()
        .test_id("served-by")
        .child(card_head("Served by", view()))
        .children(
            [ServiceKind::Nginx, ServiceKind::Php, ServiceKind::Mysql]
                .into_iter()
                .enumerate()
                .map(move |(i, kind)| {
                    let svc = computed(move || store.service(kind));
                    let id = kind.id();
                    let row = view()
                        .flex_row()
                        .items_center()
                        .gap(px(12.0))
                        .px(px(16.0))
                        .min_h(px(50.0));
                    let row = if i == 0 {
                        row
                    } else {
                        row.border_t_1().border_color(colors::BORDER)
                    };
                    row.child(dynamic(move || {
                        service_dot(svc.with(|s| {
                            s.as_ref()
                                .map(|s| (s.state, s.installed, !s.issues.is_empty()))
                        }))
                    }))
                    .child(
                        nsh_base::button()
                            .flex_1()
                            .min_w(px(0.0))
                            .on_press(move || store.open(Page::Service(kind)))
                            .child(
                                text(kind.display_name())
                                    .text_size(px(14.0))
                                    .text_color(colors::TEXT),
                            ),
                    )
                    .child(mono(move || {
                        // The site's own PHP version, if it has one.
                        let pinned = if kind == ServiceKind::Php {
                            site.with(|s| s.as_ref().and_then(|s| s.php_version.clone()))
                        } else {
                            None
                        };
                        pinned
                            .or_else(|| svc.with(|s| s.as_ref().and_then(|s| s.version.clone())))
                            .unwrap_or_default()
                    }))
                    .child(
                        btn_sm("Config", Variant::Ghost)
                            .test_id(&format!("served-config-{id}"))
                            .on_press(move || store.open(Page::Service(kind))),
                    )
                    .child(
                        btn_sm("Logs", Variant::Ghost)
                            .test_id(&format!("served-logs-{id}"))
                            .on_press(move || store.open_logs(kind)),
                    )
                }),
        )
}

/// What `wsv site info` says, and its Nginx config.
fn details_card(
    store: Store,
    name: String,
    info: Signal<Option<Result<SiteInfo, String>>>,
) -> impl IntoElement {
    // Shown elsewhere on the page.
    const SHOWN: [&str; 4] = ["Folder", "Database", "PHP", "File access"];
    panel()
        .test_id(&format!("site-details-{name}"))
        .child(card_head(
            "Details",
            dynamic(move || {
                let config = info.with(|i| {
                    i.as_ref()
                        .and_then(|r| r.as_ref().ok())
                        .and_then(|i| i.nginx_config.clone())
                });
                match config {
                    Some(c) => btn_sm("Nginx config", Variant::Ghost)
                        .test_id("open-nginx-config")
                        .on_press(move || store.open_file(PathBuf::from(&c)))
                        .into_element(),
                    None => view().into_element(),
                }
            }),
        ))
        .child(dynamic(move || match info.get() {
            None => view().p(px(16.0)).child(muted("Reading…")).into_element(),
            Some(Err(e)) => view()
                .p(px(16.0))
                .child(text(e).text_size(px(13.0)).text_color(colors::BAD))
                .into_element(),
            Some(Ok(i)) => view()
                .children(
                    i.rows
                        .into_iter()
                        .filter(|(l, _)| !SHOWN.contains(l))
                        .enumerate()
                        .map(|(n, (label, value))| {
                            kv_row(n == 0, label, mono(value).text_color(colors::TEXT), view())
                        }),
                )
                .into_element(),
        }))
}

/// Deleting it: a question first, with what goes.
fn delete_card(store: Store, site: Memo<Option<Site>>, deleting: Signal<bool>) -> impl IntoElement {
    let remove_hosts = signal(true);
    let password = Password::of(store);
    panel()
        .test_id("delete-card")
        .border_color(colors::BAD.opacity(size::TINT_LINE))
        .child(dynamic(move || {
            let Some(s) = site.get() else {
                return view().into_element();
            };
            let name = s.name.clone();
            let confirm_name = name.clone();
            view()
                .p(px(16.0))
                .gap(px(12.0))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(12.0))
                        .child(
                            view()
                                .flex_1()
                                .gap(px(2.0))
                                .child(
                                    text("Delete site")
                                        .text_size(px(14.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(colors::TEXT),
                                )
                                .child(muted(
                                    "Its database, folder, Nginx config and hosts entry.",
                                )),
                        )
                        .child(when(
                            move || !deleting.get(),
                            move || {
                                btn("Delete…", Variant::Danger)
                                    .test_id(&format!("delete-{name}"))
                                    .disabled(move || store.busy())
                                    .on_press(move || deleting.set(true))
                            },
                        )),
                )
                .child(when(
                    move || deleting.get(),
                    move || {
                        confirmation(
                            store,
                            s.clone(),
                            confirm_name.clone(),
                            deleting,
                            remove_hosts,
                            password,
                        )
                    },
                ))
                .into_element()
        }))
}

fn confirmation(
    store: Store,
    s: Site,
    name: String,
    deleting: Signal<bool>,
    remove_hosts: Signal<bool>,
    password: Password,
) -> impl IntoElement {
    let (db, user) = site::db_names(&name);
    let folder = if s.keeps_folder {
        "empties the folder (kept: it existed before the site)"
    } else {
        "removes the folder"
    };
    view()
        .test_id("delete-confirmation")
        .gap(px(12.0))
        .pt(px(12.0))
        .border_t_1()
        .border_color(colors::BORDER)
        .child(
            text(format!(
                "Delete {name}? This drops the database {db} and user {user}, {folder}, and removes the Nginx config and (if ticked) the hosts entry."
            ))
            .text_size(px(13.0))
            .text_color(colors::TEXT),
        )
        .child(well().child(mono(s.path.clone())))
        .child(check(
            format!("Remove {} from the hosts file", s.domain),
            remove_hosts,
        ))
        .child(
            view()
                .flex_row()
                .gap_2()
                .child(
                    btn("Delete site", Variant::Danger)
                        .test_id(&format!("confirm-delete-{name}"))
                        .disabled(move || store.busy())
                        .on_press(move || {
                            let name = name.clone();
                            let pw = password.given();
                            let deleted = name.clone();
                            let hosts = remove_hosts.get_untracked();
                            deleting.set(false);
                            store.run_job_then(
                                Subject::Site(name.clone()),
                                format!("Delete site {name}"),
                                move |b, r| b.delete_site(&name, pw.as_deref(), hosts, r),
                                move || {
                                    store.forget_login(&deleted);
                                    store.open(Page::Overview);
                                },
                            );
                        }),
                )
                .child(btn("Cancel", Variant::Secondary).on_press(move || deleting.set(false))),
        )
}
