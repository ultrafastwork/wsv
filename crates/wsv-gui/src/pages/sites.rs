//! The sites (recorded ones, and folders in the document root): open one,
//! create a WordPress site (in the document root or a folder of the user's,
//! at `<name>.local` or another domain), or delete one (its database, folder,
//! Nginx config and hosts entry), as `wsv site create/delete` do.

use crate::backend::{NewSite, SiteCheck, SourceInfo, StartFrom};
use crate::model::{Site, SiteInfo};
use crate::store::{Store, Tone, store};
use crate::ui::{
    Variant, badge, btn, card, check, field, heading, ibtn, icon, icons, labelled, mono, monogram,
    muted, section, segmented, tab, theme as colors, well,
};
use nsh_core::element::AdaptiveColor;
use nsh_core::file_dialog::{FileFilter, OpenDialog};
use nsh_core::prelude::*;
use std::path::{Path, PathBuf};
use wsv_core::service::php_pool::Minor;
use wsv_core::site::wordpress::{self, LATEST, Release};
use wsv_core::site::{
    self, DEFAULT_ADMIN_EMAIL, DEFAULT_ADMIN_USER, FileAccess, InstallOptions, PhpChoice,
};

/// The WordPress version choice that shows a field for any version.
const OTHER_VERSION: &str = "other";
/// The older branches offered as one-press choices, after Latest.
const OLDER_BRANCHES: usize = 3;

/// The WordPress releases from wordpress.org: not asked yet, or the answer.
#[derive(Debug, Clone, PartialEq)]
enum Releases {
    Unknown,
    Loading,
    Loaded(Vec<Release>),
    Failed(String),
}

/// What the page loaded: the document root, its sites, and whether a MySQL
/// root password is configured.
#[derive(Debug, Clone, PartialEq, Default)]
struct Loaded {
    root: String,
    sites: Vec<Site>,
    has_password: bool,
    error: Option<String>,
    /// The installed PHP versions a site can be pinned to, newest first.
    php: Vec<PhpChoice>,
}

/// What a new site starts from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Start {
    /// A fresh WordPress from wordpress.org.
    New,
    /// An existing WordPress folder, copied.
    Folder,
    /// A backup archive with a .sql dump, or a .wpress.
    Backup,
}

/// The create form's fields.
#[derive(Clone, Copy)]
struct Form {
    start: Signal<Start>,
    /// The folder or backup to start from, and the dump (empty: the one in it).
    source: Signal<String>,
    source_sql: Signal<String>,
    /// The backend's check of the source, with what it was asked about.
    source_check: Signal<Option<(StartFrom, Result<SourceInfo, String>)>>,
    open: Signal<bool>,
    name: Signal<String>,
    install: Signal<bool>,
    title: Signal<String>,
    admin_user: Signal<String>,
    admin_password: Signal<String>,
    admin_email: Signal<String>,
    add_hosts: Signal<bool>,
    /// "latest", a release, or [`OTHER_VERSION`] (then `wp_other`).
    wp_choice: Signal<String>,
    wp_other: Signal<String>,
    file_access: Signal<FileAccess>,
    releases: Signal<Releases>,
    /// The site's folder as shown: it follows the name (`auto_path`) until
    /// it is edited or picked.
    path: Signal<String>,
    /// The folder last filled in from the name.
    auto_path: Signal<String>,
    /// The domain typed under Advanced (empty: `<name>.local`).
    domain: Signal<String>,
    /// HTTPS, under Advanced.
    https: Signal<bool>,
    /// The PHP version, under Advanced (`None`: the active one).
    php: Signal<Option<Minor>>,
    advanced: Signal<bool>,
    /// The backend's check of the name, folder and domain, with what it
    /// was asked about.
    check: Signal<Option<(CheckKey, SiteCheck)>>,
}

/// The site name, and the folder and domain asked for (`None`: defaults).
type CheckKey = (String, Option<String>, Option<String>);

impl Form {
    /// The site name for what was typed, once valid.
    fn slug(self) -> Option<String> {
        self.name.with(|n| site::slug(n).ok())
    }

    /// The folder to ask for: `None` while it is the one that follows the
    /// name, or empty.
    fn custom_path(self) -> Option<String> {
        let p = self.path.with(|p| p.trim().to_owned());
        let auto = self.auto_path.with(|a| a.trim().to_owned());
        (!p.is_empty() && p != auto).then_some(p)
    }

    /// The domain to ask for: `None` while empty or the default.
    fn custom_domain(self) -> Option<String> {
        let d = self.domain.with(|d| d.trim().to_owned());
        let default = self.slug().map(|n| site::default_domain(&n));
        (!d.is_empty() && default.is_none_or(|def| !def.eq_ignore_ascii_case(&d))).then_some(d)
    }

    /// What is wrong with the typed domain as a host name (no backend needed).
    fn domain_syntax_error(self) -> Option<String> {
        self.custom_domain()
            .and_then(|d| site::validate_domain(&d).err().map(|e| e.message))
    }

    /// The domain the site gets, once the name is valid.
    fn domain_shown(self) -> Option<String> {
        let name = self.slug()?;
        Some(match self.custom_domain() {
            Some(d) => site::validate_domain(&d).unwrap_or(d),
            None => site::default_domain(&name),
        })
    }

    fn check_key(self) -> Option<CheckKey> {
        self.slug()
            .map(|n| (n, self.custom_path(), self.custom_domain()))
    }

    /// The backend's check, if it was made for what the form holds now.
    fn current_check(self) -> Option<SiteCheck> {
        let key = self.check_key()?;
        self.check.with(|c| {
            c.as_ref()
                .filter(|(k, _)| *k == key)
                .map(|(_, c)| c.clone())
        })
    }

    /// The WordPress version asked for, if it is a valid request.
    fn wp_version(self) -> Result<String, String> {
        let choice = self.wp_choice.get();
        let v = if choice == OTHER_VERSION {
            self.wp_other.with(|v| v.trim().to_owned())
        } else {
            choice
        };
        if v.is_empty() {
            return Err("Type a version, e.g. 6.8 or 6.8.3".to_owned());
        }
        wordpress::validate_version(&v)
            .map(|()| v)
            .map_err(|e| e.message)
    }

    /// Whether the site gets a fresh WordPress (and so the installer and a
    /// version choice).
    fn is_new(self) -> bool {
        self.start.get() == Start::New
    }

    /// The folder or backup asked for, once one is typed or picked.
    fn start_from(self) -> Option<StartFrom> {
        if self.start.get() == Start::New {
            return None;
        }
        let from = self.source.with(|s| s.trim().to_owned());
        let sql = self.source_sql.with(|s| s.trim().to_owned());
        (!from.is_empty()).then(|| StartFrom {
            from,
            sql: (!sql.is_empty()).then_some(sql),
        })
    }

    /// The backend's answer for the source the form holds now.
    fn current_source(self) -> Option<Result<SourceInfo, String>> {
        let key = self.start_from()?;
        self.source_check.with(|c| {
            c.as_ref()
                .filter(|(k, _)| *k == key)
                .map(|(_, r)| r.clone())
        })
    }

    /// What is wrong with the source (nothing while none is picked).
    fn source_error(self) -> Option<String> {
        let start = self.start.get();
        match self.current_source()? {
            Err(e) => Some(e),
            Ok(info) if info.archive && start == Start::Folder => {
                Some("This is a file: choose Backup to start from a backup.".to_owned())
            }
            Ok(info) if !info.archive && start == Start::Backup => {
                Some("This is a folder: choose Folder to start from it.".to_owned())
            }
            Ok(_) => None,
        }
    }

    /// Ready to create as far as the source goes.
    fn source_ready(self) -> bool {
        self.is_new()
            || (self.current_source().is_some_and(|r| r.is_ok()) && self.source_error().is_none())
    }

    /// Open the form with a fresh generated admin password.
    fn open(self) {
        if self.admin_password.with(String::is_empty)
            && let Ok(pw) = site::generate_admin_password()
        {
            self.admin_password.set(pw);
        }
        self.open.set(true);
    }
}

/// The MySQL root password entered on this page (when none is configured).
#[derive(Clone, Copy)]
struct Password {
    field: Signal<String>,
    remember: Signal<bool>,
    /// Set by "Use": the password for this session.
    given: Signal<Option<String>>,
}

/// The site whose panel is open under its row, one of each kind.
#[derive(Clone, Copy)]
struct Panels {
    /// The PHP picker.
    php: Signal<Option<String>>,
    /// The details (`wsv site info`).
    details: Signal<Option<String>>,
}

pub fn sites() -> impl IntoElement {
    let store = store();
    let loaded = signal(Loaded {
        has_password: true,
        ..Loaded::default()
    });
    effect(move || {
        store.changes.get();
        let backend = store.backend();
        spawn(async move {
            let result = blocking(move || {
                let sites = backend.sites();
                (sites, backend.has_root_password(), backend.php_versions())
            })
            .await;
            loaded.set(match result {
                Ok((Ok((root, list)), has_password, php)) => Loaded {
                    root,
                    sites: list.iter().map(Site::from).collect(),
                    has_password,
                    error: None,
                    php,
                },
                Ok((Err(e), has_password, php)) => Loaded {
                    has_password,
                    php,
                    error: Some(e.message),
                    ..Loaded::default()
                },
                Err(e) => Loaded {
                    has_password: true,
                    error: Some(e.to_string()),
                    ..Loaded::default()
                },
            });
        });
    });

    let form = Form {
        start: signal(Start::New),
        source: signal(String::new()),
        source_sql: signal(String::new()),
        source_check: signal(None),
        open: signal(false),
        name: signal(String::new()),
        install: signal(true),
        title: signal(String::new()),
        admin_user: signal(DEFAULT_ADMIN_USER.to_owned()),
        admin_password: signal(String::new()),
        admin_email: signal(DEFAULT_ADMIN_EMAIL.to_owned()),
        add_hosts: signal(true),
        wp_choice: signal(LATEST.to_owned()),
        wp_other: signal(String::new()),
        file_access: signal(FileAccess::All),
        releases: signal(Releases::Unknown),
        path: signal(String::new()),
        auto_path: signal(String::new()),
        domain: signal(String::new()),
        https: signal(false),
        php: signal(None),
        advanced: signal(false),
        check: signal(None),
    };
    // The folder follows the name (in the document root) until edited.
    effect(move || {
        let root = loaded.with(|l| l.root.clone());
        let auto = form
            .slug()
            .filter(|_| !root.is_empty())
            .map(|n| format!("{}/{n}", root.trim_end_matches(['/', '\\'])))
            .unwrap_or_default();
        let following = form
            .path
            .with_untracked(|p| form.auto_path.with_untracked(|a| p.trim() == a.trim()));
        if following {
            form.path.set(auto.clone());
        }
        form.auto_path.set(auto);
    });
    // Is the name free, the folder usable, the domain unused? Asked again
    // as they change, and once a site is created or deleted.
    effect(move || {
        store.changes.get();
        if !form.open.get() {
            return;
        }
        let Some(key) = form.check_key() else {
            return;
        };
        let backend = store.backend();
        spawn(async move {
            let k = key.clone();
            let result =
                blocking(move || backend.check_site(&k.0, k.1.as_deref(), k.2.as_deref())).await;
            // A late answer for older input is dropped.
            if let Ok(c) = result
                && form.check_key().as_ref() == Some(&key)
            {
                form.check.set(Some((key, c)));
            }
        });
    });
    // Does the folder or backup hold WordPress (and one dump)? Asked again
    // as it changes.
    effect(move || {
        if !form.open.get() {
            return;
        }
        let Some(key) = form.start_from() else {
            return;
        };
        let backend = store.backend();
        spawn(async move {
            let k = key.clone();
            let result = blocking(move || backend.check_source(&k)).await;
            if let Ok(r) = result
                && form.start_from().as_ref() == Some(&key)
            {
                form.source_check.set(Some((key, r)));
            }
        });
    });
    // wordpress.org's releases, asked for the first time the form opens.
    effect(move || {
        if !form.open.get() || form.releases.get_untracked() != Releases::Unknown {
            return;
        }
        form.releases.set(Releases::Loading);
        let backend = store.backend();
        spawn(async move {
            let result = blocking(move || backend.wordpress_releases()).await;
            form.releases.set(match result {
                Ok(Ok(list)) => Releases::Loaded(list),
                Ok(Err(e)) => Releases::Failed(e.message),
                Err(e) => Releases::Failed(e.to_string()),
            });
        });
    });
    let password = Password {
        field: signal(String::new()),
        remember: signal(true),
        given: signal(None),
    };
    let needs_password =
        move || !loaded.with(|l| l.has_password) && password.given.with(Option::is_none);
    let deleting = signal(None::<String>);
    let remove_hosts = signal(true);
    // The site whose PHP picker is open.
    let panels = Panels {
        php: signal(None),
        details: signal(None),
    };

    view()
        .gap_6()
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_end()
                .justify_between()
                .gap_4()
                .child(heading("Sites", move || {
                    loaded.with(|l| {
                        if l.root.is_empty() {
                            "Your sites, in the document root or a folder of your own.".to_owned()
                        } else {
                            format!("Your sites, in {} or a folder of your own.", l.root)
                        }
                    })
                }))
                // While the form is open, its own Cancel closes it.
                .child(when(
                    move || !form.open.get(),
                    move || {
                        ibtn(icons::ADD, "New site", Variant::Primary)
                            .test_id("new-site")
                            .on_press(move || form.open())
                    },
                )),
        )
        .child(when(needs_password, move || password_card(password)))
        .child(when(
            move || form.open.get(),
            move || create_form(store, form, password, loaded),
        ))
        .child(when(
            move || loaded.with(|l| l.error.is_some()),
            move || {
                text(move || loaded.with(|l| l.error.clone().unwrap_or_default()))
                    .text_sm()
                    .text_color(colors::BAD)
            },
        ))
        .child(dynamic(move || {
            let list = loaded.with(|l| l.sites.clone());
            let choices = loaded.with(|l| l.php.clone());
            if list.is_empty() {
                return card()
                    .items_center()
                    .py_8()
                    .child(icon(icons::GLOBE, 28.0, colors::TEXT_FAINT))
                    .child(muted("No sites yet."))
                    .into_element();
            }
            view()
                .gap_3()
                .child(section("Your sites"))
                .children(list.into_iter().map(|s| {
                    site_row(
                        store,
                        s,
                        deleting,
                        remove_hosts,
                        password,
                        panels,
                        choices.clone(),
                    )
                }))
                .into_element()
        }))
}

fn password_card(password: Password) -> impl IntoElement {
    card()
        .bg(colors::WARN.opacity(0.05))
        .border_color(colors::WARN.opacity(0.28))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_3()
                .child(icon(icons::LOCK, 15.0, colors::WARN))
                .child(
                    text("The MySQL root password is needed to create or delete sites.")
                        .flex_1()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(colors::TEXT),
                ),
        )
        .child(muted(
            "None is set in WSV_MYSQL_ROOT_PASSWORD or the Windows Credential Manager. An empty password is allowed. Settings can store it, and change MySQL's.",
        ))
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_3()
                .child(
                    field("MySQL root password", password.field)
                        .masked(true)
                        .w(px(240.0)),
                )
                .child(check("Remember it (Credential Manager)", password.remember))
                .child(
                    ibtn(icons::CHECK, "Use", Variant::Primary)
                        .test_id("use-password")
                        .on_press(move || {
                            password.given.set(Some(password.field.get_untracked()));
                        }),
                ),
        )
}

/// Below this a column of the create form would be cramped, so the form
/// stacks its columns instead.
const FORM_PANEL_MIN: f32 = 340.0;
/// Below this a pair of fields (admin user | password) stacks.
const FORM_PAIR_MIN: f32 = 150.0;

/// A grid of equal columns at least `min` wide: as many as fit, so the
/// form uses a wide window and stacks in a narrow one.
fn columns(min: f32) -> View {
    view()
        .grid()
        .grid_template_columns(format!("repeat(auto-fit, minmax({min}px, 1fr))"))
}

/// Height of a create-form column's header line: the tallest thing in one
/// (a check box), so both columns' fields start at the same height.
const PANEL_HEADER_HEIGHT: f32 = 26.0;

/// One column of the create form: a header line (a small capitals label,
/// maybe a control at its end) over its fields. Every field below is a label
/// over an input of the same height, so the two columns' rows line up.
fn form_panel(label: &'static str, extra: impl IntoElement) -> View {
    view().gap_4().child(
        view()
            .h(px(PANEL_HEADER_HEIGHT))
            .flex_row()
            .items_center()
            .justify_between()
            .gap_3()
            .child(section(label))
            .child(extra),
    )
}

/// [`labelled`] with a note at the end of the label's line instead of under
/// the field, so the field keeps the same height as its neighbours.
fn labelled_with_note(
    label: &'static str,
    note: impl IntoElement,
    control: impl IntoElement,
) -> View {
    view()
        .gap_2()
        .min_w(px(0.0))
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_3()
                .child(
                    text(label)
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(colors::TEXT_MUTED)
                        .flex_shrink_0(),
                )
                .child(note),
        )
        .child(control)
}

/// Below this a cell of the "What gets created" strip wraps to a new row.
const SUMMARY_CELL_MIN: f32 = 190.0;
/// Stands in for the site name in the summary until a valid one is typed.
const NAME_PLACEHOLDER: &str = "‹name›";

/// One cell of the "What gets created" strip: its label over its value,
/// faint while the value is only a template.
fn summary_cell(
    label: &'static str,
    value: impl Fn() -> String + 'static,
    filled: impl Fn() -> bool + 'static,
) -> View {
    view()
        .gap_1()
        .min_w(px(0.0))
        .child(text(label).text_xs().text_color(colors::TEXT_MUTED))
        .child(mono(value).number_of_lines(1).text_color(move || {
            if filled() {
                colors::TEXT
            } else {
                colors::TEXT_FAINT
            }
        }))
}

/// A small line under a field: what it means, or what is wrong with it.
fn field_note(
    content: impl IntoReactive<SharedString>,
    tone: impl IntoReactive<AdaptiveColor>,
) -> Text {
    text(content).text_xs().text_color(tone)
}

/// Lines a [`field_note`] up under a check box's label (box 18 + gap 8).
const CHECK_LABEL_INSET: f32 = 26.0;

/// A check box with a note right under its label.
fn check_with_note(check: impl IntoElement, note: impl IntoElement) -> View {
    view()
        .gap(px(2.0))
        .child(check)
        .child(view().pl(px(CHECK_LABEL_INSET)).child(note))
}

fn create_form(
    store: Store,
    form: Form,
    password: Password,
    loaded: Signal<Loaded>,
) -> impl IntoElement {
    // What is wrong with the name typed so far (nothing while it is empty):
    // not one to make a site name of, or taken. Any text works: "My site"
    // becomes my-site.
    let name_error = move || {
        form.name
            .with(|n| {
                let n = n.trim();
                (!n.is_empty())
                    .then(|| site::slug(n).err().map(|e| e.message))
                    .flatten()
            })
            .or_else(|| form.current_check().and_then(|c| c.name))
    };
    let path_error = move || form.current_check().and_then(|c| c.path.err());
    let domain_error = move || {
        form.domain_syntax_error()
            .or_else(|| form.current_check().and_then(|c| c.domain.err()))
    };
    // The site name (database, Nginx config) for what was typed, once valid.
    let valid_name = move || form.slug();
    let host = move || {
        form.domain_shown()
            .unwrap_or_else(|| "the site's host".to_owned())
    };
    // The domain, or its template until the name is valid.
    let domain_or_template = move || {
        form.domain_shown()
            .unwrap_or_else(|| site::default_domain(NAME_PLACEHOLDER))
    };
    // A summary value from the valid name, or its template until then.
    let named = move |f: fn(&str) -> String| {
        move || f(&valid_name().unwrap_or_else(|| NAME_PLACEHOLDER.to_owned()))
    };
    let filled = move || valid_name().is_some();
    let submit = move || {
        let typed = form.name.get_untracked().trim().to_owned();
        let name = match site::slug(&typed) {
            Ok(n) => n,
            Err(e) => {
                store.notify(Tone::Error, e.message, Vec::new(), e.hint);
                return;
            }
        };
        let source = form.start_from();
        let wp_version = match form.wp_version() {
            Ok(v) => v,
            Err(_) if source.is_some() => LATEST.to_owned(),
            Err(message) => {
                store.notify(Tone::Error, message, Vec::new(), None);
                return;
            }
        };
        // An empty admin password: wsv generates one and shows it. A
        // started-from site keeps its own users.
        let install = (source.is_none() && form.install.get_untracked()).then(|| InstallOptions {
            title: Some(form.title.get_untracked())
                .filter(|t| !t.trim().is_empty())
                .unwrap_or_else(|| typed.clone()),
            admin_user: form.admin_user.get_untracked(),
            admin_password: form.admin_password.get_untracked(),
            admin_email: form.admin_email.get_untracked(),
        });
        if let Some(message) = form.domain_syntax_error() {
            store.notify(Tone::Error, message, Vec::new(), None);
            return;
        }
        let new = NewSite {
            name: name.clone(),
            wp_version,
            file_access: form.file_access.get_untracked(),
            path: form.custom_path(),
            domain: form.custom_domain(),
            https: form.https.get_untracked(),
            root_password: password.given.get_untracked(),
            save_password: password.remember.get_untracked(),
            install,
            add_hosts: form.add_hosts.get_untracked(),
            source,
            php: form.php.get_untracked(),
        };
        form.open.set(false);
        form.admin_password.set(String::new());
        store.run_job(format!("Create site {name}"), move |b, r| {
            b.create_site(&new, r)
        });
    };
    card()
        .test_id("create-form")
        .gap_5()
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_3()
                .child(monogram("WP", 36.0))
                .child(
                    view()
                        .gap(px(2.0))
                        .child(
                            text("New WordPress site")
                                .text_base()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(colors::TEXT),
                        )
                        .child(
                            text("A database, an Nginx config and a hosts entry, ready to use.")
                                .text_xs()
                                .text_color(colors::TEXT_MUTED),
                        ),
                ),
        )
        .child(
            columns(FORM_PANEL_MIN)
                // Each column keeps its own height: stretched, its fields
                // (which grow) would spread apart.
                .items_start()
                .gap_x(px(40.0))
                .gap_y(px(28.0))
                // Left: the site, its address, and what creating it makes.
                .child(
                    form_panel("Site", view())
                        .child(labelled_with_note(
                            "Site name",
                            field_note(
                                move || match name_error() {
                                    Some(e) => e,
                                    None => match form.domain_shown() {
                                        Some(d) => format!(
                                            "Opens at {}",
                                            site::site_url(&d, form.https.get())
                                        ),
                                        None => "Any name, e.g. My site".to_owned(),
                                    },
                                },
                                move || {
                                    if name_error().is_some() {
                                        colors::BAD
                                    } else {
                                        colors::TEXT_FAINT
                                    }
                                },
                            )
                            .number_of_lines(1)
                            .min_w(px(0.0)),
                            field("Site name", form.name).test_id("site-name"),
                        ))
                        // The title is the site's, but only the installer
                        // sets it.
                        .child(when(
                            move || form.install.get() && form.is_new(),
                            move || {
                                labelled(
                                    "Site title (defaults to the name)",
                                    field("Site title", form.title),
                                )
                            },
                        ))
                        // What PHP may open: everything, or the site's folder.
                        .child(labelled_with_note(
                            "PHP file access",
                            view(),
                            view().gap_2().child(access_picker(form)).child(field_note(
                                move || match form.file_access.get() {
                                    FileAccess::All => "PHP may open any file you can.",
                                    FileAccess::Site => {
                                        "PHP may open only the site's folder and the temp folder (open_basedir)."
                                    }
                                },
                                colors::TEXT_FAINT,
                            )),
                        ))
                        // Where its files go: the document root, or any new
                        // or empty folder.
                        .child(labelled_with_note(
                            "Folder",
                            view(),
                            view()
                                .gap_2()
                                .child(
                                    view()
                                        .flex_row()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            field("Site folder", form.path)
                                                .test_id("site-path")
                                                .flex_1()
                                                .min_w(px(0.0)),
                                        )
                                        .child(
                                            btn("Change…", Variant::Secondary)
                                                .test_id("pick-folder")
                                                .flex_shrink_0()
                                                .on_press(move || pick_folder(store, form)),
                                        ),
                                )
                                .child(field_note(
                                    move || match (path_error(), form.current_check()) {
                                        (Some(e), _) => e,
                                        (None, Some(SiteCheck { path: Ok((_, true)), .. })) => {
                                            "An empty folder of yours: deleting the site empties it but keeps it."
                                                .to_owned()
                                        }
                                        _ if form.custom_path().is_some() => {
                                            "A new folder is created there.".to_owned()
                                        }
                                        _ => "In the document root. Any new or empty folder works."
                                            .to_owned(),
                                    },
                                    move || {
                                        if path_error().is_some() {
                                            colors::BAD
                                        } else {
                                            colors::TEXT_FAINT
                                        }
                                    },
                                )),
                        ))
                        // The hosts entry that makes the address resolve.
                        .child(check_with_note(
                            check(
                                move || format!("Add {} to the hosts file", host()),
                                form.add_hosts,
                            ),
                            field_note(
                                "Windows may ask for administrator rights.",
                                colors::TEXT_FAINT,
                            ),
                        ))
                        // Rarely changed: the domain and HTTPS.
                        .child(advanced_toggle(form))
                        .child(when(
                            move || form.advanced.get(),
                            move || {
                                view()
                                    .gap_4()
                                    .child(labelled_with_note(
                                        "Domain",
                                        view(),
                                        view()
                                            .gap_2()
                                            .child(
                                                field("e.g. my-site.test", form.domain)
                                                    .test_id("site-domain"),
                                            )
                                            .child(field_note(
                                                move || match domain_error() {
                                                    Some(e) => e,
                                                    None if form.custom_domain().is_some() => {
                                                        "Any host name: the hosts entry points it at this PC."
                                                            .to_owned()
                                                    }
                                                    None => format!(
                                                        "Empty: {}",
                                                        domain_or_template()
                                                    ),
                                                },
                                                move || {
                                                    if domain_error().is_some() {
                                                        colors::BAD
                                                    } else {
                                                        colors::TEXT_FAINT
                                                    }
                                                },
                                            )),
                                    ))
                                    .child(labelled_with_note(
                                        "HTTPS",
                                        view(),
                                        view().gap_2().child(https_picker(form)).child(field_note(
                                            move || {
                                                if form.https.get() {
                                                    "Certified by wsv's local CA (Windows may ask to trust it)."
                                                } else {
                                                    "Plain http://. Can be turned on later from the site's row."
                                                }
                                            },
                                            colors::TEXT_FAINT,
                                        )),
                                    ))
                            },
                        )),
                )
                // Right: WordPress, installed now or left for the browser.
                .child(
                    form_panel(
                        "WordPress",
                        when(
                            move || form.is_new(),
                            move || check("Run the WordPress installer now", form.install),
                        ),
                    )
                    // Its note on the label's line, so this row lines up
                    // with the site name's.
                    .child(labelled_with_note(
                        "Start from",
                        field_note(
                            move || match form.start.get() {
                                Start::New => "A fresh WordPress from wordpress.org",
                                Start::Folder => "A WordPress folder, copied",
                                Start::Backup => "A zip, .tar.gz or .tar.xz plus a .sql dump, or a .wpress",
                            },
                            colors::TEXT_FAINT,
                        )
                        .number_of_lines(1)
                        .min_w(px(0.0)),
                        start_picker(form),
                    ))
                    .child(when(
                        move || !form.is_new(),
                        move || source_rows(store, form),
                    ))
                    .child(when(
                        move || form.is_new(),
                        move || new_wordpress_rows(form),
                    ))
                    // Next to WordPress's version, whatever it starts from.
                    .child(php_row(form, loaded)),
                ),
        )
        // Across the whole form: what pressing Create will make, filled in
        // as the name is typed.
        .child(
            well()
                .p_4()
                .gap_3()
                .child(
                    text("What gets created")
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(colors::TEXT_MUTED),
                )
                .child(
                    columns(SUMMARY_CELL_MIN)
                        .gap_x(px(24.0))
                        .gap_y(px(12.0))
                        .child(summary_cell(
                            "Folder",
                            move || {
                                let shown = form.path.with(|p| p.trim().to_owned());
                                if shown.is_empty() {
                                    let root = loaded.with(|l| l.root.clone());
                                    format!(
                                        "{}/{NAME_PLACEHOLDER}",
                                        root.trim_end_matches(['/', '\\'])
                                    )
                                } else {
                                    shown
                                }
                            },
                            move || filled() && path_error().is_none(),
                        )
                        // A whole row: a folder path is too long for a cell.
                        .col_span_full())
                        .child(summary_cell(
                            "Database",
                            named(|n| site::db_names(n).0),
                            filled,
                        ))
                        .child(summary_cell(
                            "Database user",
                            named(|n| site::db_names(n).1),
                            filled,
                        ))
                        .child(summary_cell(
                            "Address",
                            move || site::site_url(&domain_or_template(), form.https.get()),
                            move || filled() && domain_error().is_none(),
                        ))
                        .child(summary_cell(
                            "Hosts entry",
                            move || {
                                if form.add_hosts.get() {
                                    format!("127.0.0.1 {}", domain_or_template())
                                } else {
                                    "not added".to_owned()
                                }
                            },
                            move || filled() && domain_error().is_none() && form.add_hosts.get(),
                        ))
                        .child(summary_cell(
                            "WordPress",
                            move || match form.wp_version() {
                                _ if !form.is_new() => {
                                    let info = form.current_source().and_then(Result::ok);
                                    let wpress = info.as_ref().is_some_and(|i| i.wpress);
                                    let raw = info.and_then(|i| i.version);
                                    let version =
                                        raw.as_ref().map(|v| format!(" ({v})")).unwrap_or_default();
                                    if form.start.get() == Start::Folder {
                                        format!("from the folder{version}")
                                    } else if wpress {
                                        // The release is downloaded; the note above says
                                        // the rest.
                                        format!("{} (downloaded)", raw.as_deref().unwrap_or("latest"))
                                    } else {
                                        format!("from the backup{version}")
                                    }
                                }
                                Ok(v) if v == LATEST => latest_release(form)
                                    .map_or_else(|| "latest".to_owned(), |l| format!("{l} (latest)")),
                                Ok(v) => format!("{v} (no core auto-updates)"),
                                Err(_) => "‹version›".to_owned(),
                            },
                            move || {
                                if form.is_new() {
                                    form.wp_version().is_ok()
                                } else {
                                    form.source_ready()
                                }
                            },
                        ))
                        .child(summary_cell(
                            "PHP",
                            move || {
                                loaded.with(|l| {
                                    let pick = form.php.get();
                                    let version = match pick {
                                        Some(m) => l.php.iter().find(|c| c.php == m),
                                        None => l.php.iter().find(|c| c.active),
                                    };
                                    match (pick, version) {
                                        (None, Some(c)) => format!("{} (active)", c.version),
                                        (None, None) => "the active version".to_owned(),
                                        (Some(_), Some(c)) => format!("{} (pinned)", c.version),
                                        (Some(m), None) => format!("{m} (not installed)"),
                                    }
                                })
                            },
                            || true,
                        ))
                        .child(summary_cell(
                            "PHP file access",
                            move || form.file_access.get().label().to_owned(),
                            || true,
                        )),
                ),
        )
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_2()
                .child(
                    ibtn(icons::ADD, "Create site", Variant::Primary)
                        .test_id("create-site")
                        .disabled(move || {
                            store.busy()
                                || form.name.with(|n| n.trim().is_empty())
                                || name_error().is_some()
                                || path_error().is_some()
                                || domain_error().is_some()
                                || (form.is_new() && form.wp_version().is_err())
                                || !form.source_ready()
                        })
                        .on_press(submit),
                )
                .child(
                    btn("Cancel", Variant::Ghost)
                        .test_id("cancel-create")
                        .on_press(move || form.open.set(false)),
                ),
        )
}

/// The WordPress column's rows for a fresh WordPress: the installer's
/// details and the version.
fn new_wordpress_rows(form: Form) -> impl IntoElement {
    view()
        .gap_4()
        .child(when(
            move || !form.install.get(),
            move || {
                field_note(
                    "WordPress's own setup page opens when you first visit the site.",
                    colors::TEXT_FAINT,
                )
            },
        ))
        .child(when(
            move || form.install.get(),
            move || {
                view()
                    .gap_4()
                    .child(
                        columns(FORM_PAIR_MIN)
                            .gap_4()
                            // Not `labelled`: its 200 px minimum
                            // would stack the pair sooner.
                            .child(labelled_with_note(
                                "Admin user",
                                view(),
                                field("Admin user", form.admin_user),
                            ))
                            // Shown, as it was generated for the
                            // user to keep (or replace).
                            .child(labelled_with_note(
                                "Admin password",
                                field_note("Generated", colors::TEXT_FAINT)
                                    .number_of_lines(1)
                                    .min_w(px(0.0)),
                                field("Admin password", form.admin_password)
                                    .test_id("admin-password"),
                            )),
                    )
                    // With a note, as tall as PHP file access beside it.
                    .child(labelled(
                        "Admin email",
                        view()
                            .gap_2()
                            .child(field("Admin email", form.admin_email))
                            .child(field_note(
                                "Where WordPress sends its notices.",
                                colors::TEXT_FAINT,
                            )),
                    ))
            },
        ))
        .child(labelled_with_note(
            "WordPress version",
            view(),
            version_picker(form),
        ))
}

/// The WordPress column's rows for a site started from a folder or backup:
/// which one, and its dump.
fn source_rows(store: Store, form: Form) -> impl IntoElement {
    let error = move || form.source_error();
    view()
        .gap_4()
        .child(labelled_with_note(
            "Folder or backup",
            view(),
            view()
                .gap_2()
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(
                            field("Folder or backup file", form.source)
                                .test_id("source-path")
                                .flex_1()
                                .min_w(px(0.0)),
                        )
                        .child(
                            btn("Change…", Variant::Secondary)
                                .test_id("pick-source")
                                .flex_shrink_0()
                                .on_press(move || pick_source(store, form)),
                        ),
                )
                .child(field_note(
                    move || match (error(), form.current_source()) {
                        (Some(e), _) => e,
                        (None, Some(Ok(info))) if info.wpress => {
                            let version = info
                                .version
                                .map_or_else(|| "the latest WordPress".to_owned(), |v| format!("WordPress {v}"));
                            match info.dump {
                                Some(d) => format!("All-in-One WP Migration backup: {version} is downloaded, its wp-content added; database dump: {d}"),
                                None => format!("All-in-One WP Migration backup: {version} is downloaded, its wp-content added."),
                            }
                        }
                        (None, Some(Ok(info))) => {
                            let version = info
                                .version
                                .map_or_else(|| "WordPress".to_owned(), |v| format!("WordPress {v}"));
                            match info.dump {
                                Some(d) => format!("{version}; database dump: {d}"),
                                None => format!("{version}; its .sql dump is found when it is extracted."),
                            }
                        }
                        _ if form.start_from().is_some() => "Checking…".to_owned(),
                        _ => "Type a path or press Change….".to_owned(),
                    },
                    move || {
                        if error().is_some() {
                            colors::BAD
                        } else {
                            colors::TEXT_FAINT
                        }
                    },
                )),
        ))
        .child(labelled_with_note(
            "Database dump",
            view(),
            view()
                .gap_2()
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(
                            field("Found in the folder or backup", form.source_sql)
                                .test_id("source-sql")
                                .flex_1()
                                .min_w(px(0.0)),
                        )
                        .child(
                            btn("Change…", Variant::Secondary)
                                .test_id("pick-sql")
                                .flex_shrink_0()
                                .on_press(move || pick_dump(store, form)),
                        ),
                )
                .child(field_note(
                    move || {
                        let url = form.domain_shown().map_or_else(
                            || "the new address".to_owned(),
                            |d| site::site_url(&d, form.https.get()),
                        );
                        format!("Optional: a .sql or .sql.gz. Its old address becomes {url} throughout the database.")
                    },
                    colors::TEXT_FAINT,
                )),
        ))
}

/// A fresh WordPress, or one from a folder or backup.
fn start_picker(form: Form) -> impl IntoElement {
    let choice = move |start: Start, label: &'static str, id: &'static str| {
        tab(label, move || form.start.get() == start)
            .test_id(id)
            .on_press(move || form.start.set(start))
    };
    segmented()
        .child(choice(Start::New, "New", "start-new"))
        .child(choice(Start::Folder, "Folder", "start-folder"))
        .child(choice(Start::Backup, "Backup", "start-backup"))
}

/// Where a picker opens: the folder a field points into (or the nearest one
/// above it that exists).
fn start_dir(field: &str) -> Option<PathBuf> {
    // The fields show forward slashes; the shell parses only native ones
    // (a start folder of "C:/www" is silently ignored).
    let current = PathBuf::from(field.trim().replace('/', std::path::MAIN_SEPARATOR_STR));
    current
        .ancestors()
        .find(|p| p.is_dir())
        .map(Path::to_path_buf)
}

/// Show `dialog`; the path picked goes into `target`.
fn pick_into(store: Store, dialog: OpenDialog, target: Signal<String>) {
    spawn(async move {
        match pick_paths(dialog).await {
            Ok(Some(paths)) => {
                if let Some(p) = paths.first() {
                    target.set(wsv_core::fsutil::posix(p));
                }
            }
            Ok(None) => {}
            Err(e) => store.notify(
                Tone::Error,
                format!("Could not show the picker: {e}"),
                Vec::new(),
                Some("Type the path into the field instead.".to_owned()),
            ),
        }
    });
}

/// The WordPress folder or backup file to start from.
fn pick_source(store: Store, form: Form) {
    let mut dialog = if form.start.get_untracked() == Start::Folder {
        OpenDialog::folders()
            .title("Choose the WordPress folder to start from")
            .button_label("Use this folder")
    } else {
        OpenDialog::files()
            .title("Choose the backup to start from")
            .button_label("Use this backup")
            .filter(FileFilter::new(
                "Backups",
                ["zip", "gz", "tgz", "xz", "wpress"],
            ))
    };
    if let Some(dir) = start_dir(&form.source.get_untracked()) {
        dialog = dialog.directory(dir);
    }
    pick_into(store, dialog, form.source);
}

/// The dump to import.
fn pick_dump(store: Store, form: Form) {
    let mut dialog = OpenDialog::files()
        .title("Choose the database dump to import")
        .button_label("Use this dump")
        .filter(FileFilter::new("Database dumps", ["sql", "gz"]));
    let near = form.source_sql.get_untracked();
    let near = if near.trim().is_empty() {
        form.source.get_untracked()
    } else {
        near
    };
    if let Some(dir) = start_dir(&near) {
        dialog = dialog.directory(dir);
    }
    pick_into(store, dialog, form.source_sql);
}
/// Shows or hides the rarely changed options.
fn advanced_toggle(form: Form) -> impl IntoElement {
    view().flex_row().child(dynamic(move || {
        let glyph = if form.advanced.get() {
            icons::CHEVRON_DOWN
        } else {
            icons::CHEVRON_RIGHT
        };
        ibtn(glyph, "Advanced", Variant::Ghost)
            .test_id("advanced")
            // The glyph lines up with the labels above, not the padding.
            .ml(px(-12.0))
            .on_press(move || form.advanced.set(!form.advanced.get_untracked()))
            .into_element()
    }))
}

/// The system's folder picker, opened where the folder field points (or
/// the nearest folder above it that exists).
fn pick_folder(store: Store, form: Form) {
    let mut dialog = OpenDialog::folders()
        .title("Choose the site's folder: a new or empty one")
        .button_label("Use this folder");
    if let Some(dir) = start_dir(&form.path.get_untracked()) {
        dialog = dialog.directory(dir);
    }
    pick_into(store, dialog, form.path);
}

/// The newest release, once wordpress.org has said.
fn latest_release(form: Form) -> Option<String> {
    form.releases.with(|r| match r {
        Releases::Loaded(list) => list.iter().find(|r| r.latest).map(|r| r.version.clone()),
        _ => None,
    })
}

/// All files, or only the site's folder (PHP's open_basedir).
fn access_picker(form: Form) -> impl IntoElement {
    let choice = move |access: FileAccess| {
        tab(access.label(), move || form.file_access.get() == access)
            .test_id(&format!("access-{}", access.id()))
            .on_press(move || form.file_access.set(access))
    };
    segmented()
        .child(choice(FileAccess::All))
        .child(choice(FileAccess::Site))
}

/// The create form's PHP version: the active one, or one to pin the site to.
fn php_row(form: Form, loaded: Signal<Loaded>) -> impl IntoElement {
    labelled_with_note(
        "PHP version",
        view(),
        view()
            .gap_2()
            .child(dynamic(move || {
                let choices = loaded.with(|l| l.php.clone());
                php_tabs(
                    &choices,
                    move || form.php.get(),
                    "php-",
                    move |p| form.php.set(p),
                )
                .into_element()
            }))
            .child(field_note(
                move || loaded.with(|l| php_meaning(&l.php, form.php.get())),
                colors::TEXT_FAINT,
            )),
    )
}

/// "Default (8.6)" (the active version) and each installed PHP version;
/// `pick` gets the one pressed (`None`: the default). Test ids are
/// `<prefix>default` and `<prefix>8.3`.
fn php_tabs(
    choices: &[PhpChoice],
    selected: impl Fn() -> Option<Minor> + Copy + 'static,
    prefix: &str,
    pick: impl Fn(Option<Minor>) + Clone + 'static,
) -> View {
    let default_label = choices
        .iter()
        .find(|c| c.active)
        .map_or_else(|| "Default".to_owned(), |c| format!("Default ({})", c.php));
    let first = {
        let pick = pick.clone();
        tab(default_label, move || selected().is_none())
            .test_id(&format!("{prefix}default"))
            .on_press(move || pick(None))
    };
    segmented().child(first).children(choices.iter().map(|c| {
        let m = c.php;
        let pick = pick.clone();
        tab(m.to_string(), move || selected() == Some(m))
            .test_id(&format!("{prefix}{m}"))
            .on_press(move || pick(Some(m)))
    }))
}

/// What a PHP choice means, for the note under its picker.
fn php_meaning(choices: &[PhpChoice], pick: Option<Minor>) -> String {
    let active = choices.iter().find(|c| c.active);
    match pick {
        None => match active {
            Some(a) => format!(
                "The active version (PHP {}), and later whichever one you activate.",
                a.version
            ),
            None => "The active version (none is installed yet).".to_owned(),
        },
        Some(m) => match choices.iter().find(|c| c.php == m) {
            Some(c) if c.active => format!(
                "PHP {}: the active version now; the site stays on {m} when another is activated.",
                c.version
            ),
            Some(c) => format!(
                "PHP {}, in a pool of its own (ports {}+), started with PHP.",
                c.version,
                m.base_port()
            ),
            None => format!(
                "PHP {m} is not installed: wsv stack install php --version {m} --no-activate"
            ),
        },
    }
}

/// Plain HTTP, or HTTPS with a certificate from the local CA.
fn https_picker(form: Form) -> impl IntoElement {
    let choice = move |on: bool, label: &'static str, id: &'static str| {
        tab(label, move || form.https.get() == on)
            .test_id(id)
            .on_press(move || form.https.set(on))
    };
    segmented()
        .child(choice(false, "Off", "https-off"))
        .child(choice(true, "On", "https-on"))
}

/// Latest, the newest release of the last few branches, or any version
/// typed in ("Other…"), with what the choice means under it.
fn version_picker(form: Form) -> impl IntoElement {
    view()
        .gap_2()
        .child(dynamic(move || {
            let latest = latest_release(form);
            let older: Vec<String> = form.releases.with(|r| match r {
                Releases::Loaded(list) => list
                    .iter()
                    .filter(|r| !r.latest)
                    .take(OLDER_BRANCHES)
                    .map(|r| r.version.clone())
                    .collect(),
                _ => Vec::new(),
            });
            let mut choices = vec![(
                LATEST.to_owned(),
                latest.map_or_else(|| "Latest".to_owned(), |v| format!("Latest ({v})")),
            )];
            choices.extend(older.into_iter().map(|v| (v.clone(), v)));
            choices.push((OTHER_VERSION.to_owned(), "Other…".to_owned()));
            // `tab` wants a `Copy` test: the values live in a signal, each
            // tab knows its index.
            let values = signal(choices.iter().map(|(v, _)| v.clone()).collect::<Vec<_>>());
            segmented()
                .children(
                    choices
                        .into_iter()
                        .enumerate()
                        .map(move |(i, (value, label))| {
                            let selected =
                                move || values.with(|v| form.wp_choice.with(|c| *c == v[i]));
                            tab(label, selected)
                                .test_id(&format!("wp-{value}"))
                                .on_press(move || form.wp_choice.set(value.clone()))
                        }),
                )
                .into_element()
        }))
        .child(when(
            move || form.wp_choice.with(|c| c == OTHER_VERSION),
            move || {
                field("e.g. 6.8 or 6.8.3", form.wp_other)
                    .test_id("wp-other-version")
                    .w(px(220.0))
            },
        ))
        .child(field_note(
            move || {
                let other = form.wp_choice.with(|c| c == OTHER_VERSION);
                match (form.wp_version(), form.releases.get()) {
                    (Err(e), _) if other && form.wp_other.with(|v| !v.trim().is_empty()) => e,
                    (Err(_), _) => {
                        "A branch (6.8: its newest release) or a release (6.8.3).".to_owned()
                    }
                    (Ok(v), Releases::Failed(e)) if v == LATEST => {
                        format!("Could not list the releases ({e}); Latest and Other still work.")
                    }
                    (Ok(_), Releases::Loading) => {
                        "Asking wordpress.org for its releases…".to_owned()
                    }
                    (Ok(v), _) if v == LATEST => {
                        "The newest release; WordPress keeps itself updated.".to_owned()
                    }
                    (Ok(_), _) => "Core auto-updates stay off, to keep this version.".to_owned(),
                }
            },
            move || {
                let typed_badly = form.wp_choice.with(|c| c == OTHER_VERSION)
                    && form.wp_other.with(|v| !v.trim().is_empty())
                    && form.wp_version().is_err();
                if typed_badly {
                    colors::BAD
                } else {
                    colors::TEXT_FAINT
                }
            },
        ))
}

/// Fits "Use HTTPS" with its icon.
const HTTPS_BUTTON_WIDTH: f32 = 118.0;

/// Under a site's row: its PHP version, switched as soon as one is pressed
/// (reversible, so no question first).
fn php_panel(
    store: Store,
    name: String,
    pinned: Option<Minor>,
    choices: Vec<PhpChoice>,
    php_open: Signal<Option<String>>,
) -> impl IntoElement {
    let pick = {
        let name = name.clone();
        move |p: Option<Minor>| {
            php_open.set(None);
            if p == pinned {
                return;
            }
            let name = name.clone();
            let what = p.map_or_else(
                || "the active PHP version".to_owned(),
                |m| format!("PHP {m}"),
            );
            store.run_job(format!("Switch {name} to {what}"), move |b, r| {
                b.set_php(&name, p, r)
            });
        }
    };
    view()
        .test_id(&format!("php-panel-{name}"))
        .gap_3()
        .p_4()
        .rounded(px(8.0))
        .bg(colors::RAISED)
        .border_1()
        .border_color(colors::BORDER_STRONG)
        .child(
            text(format!("PHP version for {name}"))
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(colors::TEXT),
        )
        .child(php_tabs(
            &choices,
            move || pinned,
            &format!("site-php-{name}-"),
            pick,
        ))
        .child(
            view()
                .gap_1()
                .child(field_note(
                    php_meaning(&choices, pinned),
                    colors::TEXT_FAINT,
                ))
                .child(field_note(
                    "More versions: Stack page, PHP, Install only.",
                    colors::TEXT_FAINT,
                )),
        )
        .child(
            view().flex_row().child(
                btn("Close", Variant::Ghost)
                    .test_id(&format!("php-close-{name}"))
                    // Its text lines up with the notes, not its padding.
                    .ml(px(-12.0))
                    .on_press(move || php_open.set(None)),
            ),
        )
}

/// Fits "PHP 8.3" with its icon.
const PHP_BUTTON_WIDTH: f32 = 104.0;

/// A site's details under its row, read when it opens (and after a job).
fn details_panel(store: Store, name: String, open: Signal<Option<String>>) -> impl IntoElement {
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
    view()
        .test_id(&format!("site-details-{name}"))
        .gap_3()
        .p_4()
        .rounded(px(8.0))
        .bg(colors::WELL)
        .border_1()
        .border_color(colors::BORDER)
        .child(dynamic(move || match info.get() {
            None => muted("Reading…").into_element(),
            Some(Err(e)) => text(e).text_sm().text_color(colors::BAD).into_element(),
            Some(Ok(i)) => view()
                .gap_2()
                .children(i.rows.iter().map(|(label, value)| {
                    view()
                        .flex_row()
                        .items_start()
                        .gap_3()
                        .child(
                            text(*label)
                                .w(px(110.0))
                                .flex_shrink_0()
                                .text_xs()
                                .text_color(colors::TEXT_FAINT),
                        )
                        .child(mono(value.clone()).flex_1().min_w(px(0.0)))
                }))
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .gap_2()
                        .pt_2()
                        .children(i.nginx_config.clone().map(|c| {
                            ibtn(icons::CODE, "Open Nginx config", Variant::Secondary)
                                .on_press(move || store.open_file(PathBuf::from(&c)))
                        }))
                        .child(btn("Close", Variant::Ghost).on_press(move || open.set(None))),
                )
                .into_element(),
        }))
}

fn site_row(
    store: Store,
    s: Site,
    deleting: Signal<Option<String>>,
    remove_hosts: Signal<bool>,
    password: Password,
    panels: Panels,
    choices: Vec<PhpChoice>,
) -> impl IntoElement {
    let php_open = panels.php;
    let details_open = panels.details;
    let showing_details = {
        let name = s.name.clone();
        move || details_open.with(|o| o.as_deref() == Some(name.as_str()))
    };
    let pinned: Option<Minor> = s.php.as_deref().and_then(Minor::parse);
    let php_missing = pinned.is_some() && s.php_version.is_none();
    let picking = {
        let name = s.name.clone();
        move || php_open.with(|o| o.as_deref() == Some(name.as_str()))
    };
    let name = s.name.clone();
    let confirming = {
        let name = name.clone();
        move || deleting.with(|d| d.as_deref() == Some(name.as_str()))
    };
    let (url, path) = (s.url.clone(), s.path.clone());
    let initial: String = s.name.chars().take(2).collect::<String>().to_uppercase();
    card()
        .p_4()
        .gap_3()
        .transition()
        .hover(|s| s.bg(colors::SURFACE_HOVER))
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_3()
                .child(monogram(initial, 40.0))
                .child(
                    view()
                        .flex_1()
                        .min_w(px(160.0))
                        .gap(px(2.0))
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .child(
                                    text(s.name.clone())
                                        .text_base()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(colors::TEXT),
                                )
                                .child(badge(s.kind, colors::ACCENT_TEXT))
                                .child(when(
                                    move || s.https,
                                    || badge("HTTPS", colors::OK),
                                ))
                                // A pinned PHP version (amber: not installed).
                                .child(when(
                                    move || pinned.is_some(),
                                    move || {
                                        let m = pinned.map(|m| m.to_string()).unwrap_or_default();
                                        badge(
                                            format!("PHP {m}"),
                                            if php_missing { colors::WARN } else { colors::ACCENT_TEXT },
                                        )
                                    },
                                )),
                        )
                        .child(
                            text(s.url.clone())
                                .text_xs()
                                .text_color(colors::TEXT_MUTED)
                                .number_of_lines(1),
                        )
                        .child(
                            text(if s.missing {
                                format!("{} (folder missing)", s.path)
                            } else {
                                s.path.clone()
                            })
                            .text_xs()
                            .text_color(if s.missing {
                                colors::WARN
                            } else {
                                colors::TEXT_FAINT
                            })
                            .number_of_lines(1),
                        ),
                )
                // One group: in a narrow window the buttons move to a line of
                // their own together, not some under the name and some beside it.
                // No wider than the row: in a narrow one the buttons wrap
                // instead of running past the card's edge.
                .child(
                    view()
                        .max_w(relative(1.0))
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap_3()
                        .child(
                            ibtn(icons::OPEN, "Open", Variant::Secondary)
                                .on_press(move || store.open_link(url.clone())),
                        )
                        .child(
                            ibtn(icons::FOLDER, "Folder", Variant::Secondary)
                                .on_press(move || store.open_file(PathBuf::from(&path))),
                        )
                        // Opens the site's details under the row (`wsv site info`).
                        .child({
                            let name = name.clone();
                            ibtn(icons::DOCUMENT, "Details", Variant::Secondary)
                                .test_id(&format!("details-{name}"))
                                .on_press(move || {
                                    let open = details_open
                                        .with_untracked(|o| o.as_deref() == Some(name.as_str()));
                                    details_open.set((!open).then(|| name.clone()));
                                })
                        })
                        // Switches to the other one; reversible, so no question first.
                        .child({
                    let name = name.clone();
                    let on = !s.https;
                    let label = if on { "Use HTTPS" } else { "Use HTTP" };
                    ibtn(icons::LOCK, label, Variant::Secondary)
                        .test_id(&format!("https-{name}"))
                        // As wide for both labels, so rows' buttons line up.
                        .min_w(px(HTTPS_BUTTON_WIDTH))
                        .disabled(move || store.busy() || s.missing)
                        .on_press(move || {
                            let name = name.clone();
                            let pw = password.given.get_untracked();
                            let state = if on { "on" } else { "off" };
                            store.run_job(format!("HTTPS {state} for {name}"), move |b, r| {
                                b.set_https(&name, on, pw.as_deref(), r)
                            });
                        })
                })
                // Opens the PHP picker under the row.
                .child({
                    let name = name.clone();
                    let label = pinned.map_or_else(|| "PHP".to_owned(), |m| format!("PHP {m}"));
                    ibtn(icons::CODE, label, Variant::Secondary)
                        .test_id(&format!("php-{name}"))
                        .min_w(px(PHP_BUTTON_WIDTH))
                        .disabled(move || store.busy() || s.missing)
                        .on_press(move || {
                            let open = php_open.with_untracked(|o| o.as_deref() == Some(name.as_str()));
                            php_open.set((!open).then(|| name.clone()));
                        })
                })
                .child({
                    let name = name.clone();
                    ibtn(icons::DELETE, "Delete", Variant::Danger)
                        .test_id(&format!("delete-{name}"))
                        .disabled(move || store.busy())
                        .on_press(move || deleting.set(Some(name.clone())))
                }),
                ),
        )
        .child(when(picking, {
            let name = name.clone();
            move || php_panel(store, name.clone(), pinned, choices.clone(), php_open)
        }))
        .child(when(showing_details, {
            let name = name.clone();
            move || details_panel(store, name.clone(), details_open)
        }))
        .child(when(confirming, move || {
            let name = name.clone();
            let db = site::db_names(&name);
            let folder = if s.keeps_folder {
                "empties the folder (kept: it existed before the site)"
            } else {
                "removes the folder"
            };
            view()
                .gap_3()
                .p_4()
                .rounded(px(8.0))
                .bg(colors::BAD.opacity(0.06))
                .border_1()
                .border_color(colors::BAD.opacity(0.28))
                .child(
                    view()
                        .flex_row()
                        .items_start()
                        .gap_3()
                        .child(icon(icons::WARNING, 14.0, colors::BAD).pt(px(2.0)))
                        .child(
                            text(format!(
                                "Delete {name}? This drops the database {} and user {}, {folder}, and removes the Nginx config and (if ticked) the hosts entry.",
                                db.0, db.1
                            ))
                            .flex_1()
                            .text_sm()
                            .text_color(colors::TEXT),
                        ),
                )
                .child(well().child(mono(s.path.clone())))
                .child(check(format!("Remove {} from the hosts file", s.domain), remove_hosts))
                .child(
                    view()
                        .flex_row()
                        .gap_2()
                        .child({
                            let name = name.clone();
                            ibtn(icons::DELETE, "Delete site", Variant::Danger)
                                .test_id(&format!("confirm-delete-{name}"))
                                .disabled(move || store.busy())
                                .on_press(move || {
                                    let name = name.clone();
                                    let pw = password.given.get_untracked();
                                    let hosts = remove_hosts.get_untracked();
                                    deleting.set(None);
                                    store.run_job(format!("Delete site {name}"), move |b, r| {
                                        b.delete_site(&name, pw.as_deref(), hosts, r)
                                    });
                                })
                        })
                        .child(
                            btn("Cancel", Variant::Secondary)
                                .on_press(move || deleting.set(None)),
                        ),
                )
        }))
}
