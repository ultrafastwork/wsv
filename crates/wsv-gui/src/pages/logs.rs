//! A service's log files (or the supervisor's), tailed: the last lines,
//! read again every second while this screen is open (and only then: its
//! timer goes with it).

use crate::backend::{Backend, LOG_TAIL_LINES};
use crate::store::store;
use crate::ui::{
    Variant, card, check, heading, ibtn, icon, icons, mono, segmented, tab, theme as colors, well,
};
use nsh_core::prelude::*;
use std::path::PathBuf;
use std::time::Duration;
use wsv_core::ServiceKind;
use wsv_core::logs::LogFile;

const REFRESH_EVERY: Duration = Duration::from_secs(1);

/// Whose logs: a service's, or the supervisor's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    Service(ServiceKind),
    Supervisor,
}

/// A log to choose: its short name and path.
#[derive(Debug, Clone, PartialEq)]
struct LogChoice {
    name: String,
    path: PathBuf,
}

fn files_of(backend: &dyn Backend, source: Source) -> Vec<LogChoice> {
    match source {
        Source::Service(kind) => backend
            .log_files(kind)
            .into_iter()
            .map(|f: LogFile| LogChoice {
                name: f.name,
                path: f.path,
            })
            .collect(),
        Source::Supervisor => vec![LogChoice {
            name: "wsvd.log".into(),
            path: backend.supervisor_log(),
        }],
    }
}

/// What the screen shows of the selected file.
#[derive(Debug, Clone, PartialEq, Default)]
struct Shown {
    text: String,
    /// "12.3 KB · last 500 lines", or why there is nothing.
    info: String,
}

pub fn logs() -> impl IntoElement {
    let store = store();
    let backend = store.backend();
    // The service last chosen here or on the Stack page.
    let kind = signal(Source::Service(store.focus.get_untracked()));
    let files = signal(Vec::<LogChoice>::new());
    let selected = signal(0_usize);
    let shown = signal(Shown::default());
    let follow = signal(true);
    let reading = stored(false);
    let scroller = element_ref();

    let path = move || files.with(|f| f.get(selected.get()).map(|f| f.path.clone()));

    // The files of the chosen service (MySQL's come from my.ini).
    let b = backend.clone();
    effect(move || {
        let kind = kind.get();
        let b = b.clone();
        spawn(async move {
            if let Ok(list) = blocking(move || files_of(&*b, kind)).await {
                untracked(|| {
                    selected.set(0);
                    files.set(list);
                });
            }
        });
    });

    let read = {
        let backend = backend.clone();
        move || {
            let Some(path) = untracked(path) else {
                shown.set(Shown {
                    text: String::new(),
                    info: "This service has no log file.".into(),
                });
                return;
            };
            if reading.replace(true) {
                return;
            }
            let backend = backend.clone();
            spawn(async move {
                let result = blocking(move || read_tail(&*backend, path)).await;
                reading.replace(false);
                if let Ok(next) = result {
                    shown.set(next);
                }
            });
        }
    };
    // Read at once when the file changes, then every second.
    let first = read.clone();
    effect(move || {
        let _ = path();
        first();
    });
    set_interval(REFRESH_EVERY, read);

    // New lines: keep the end in view while following.
    effect(move || {
        shown.with(|_| ());
        if untracked(|| follow.get()) {
            scroller.scroll_to_end(false);
        }
    });

    view()
        .flex_1()
        .gap_6()
        .child(heading(
            "Logs",
            "The end of each log, read again every second while this page is open.",
        ))
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_4()
                .child(
                    segmented()
                        .children(ServiceKind::ALL.map(|k| {
                            let src = Source::Service(k);
                            tab(k.stack_name(), move || kind.get() == src)
                                .test_id(&format!("logs-{}", k.id()))
                                .on_press(move || {
                                    kind.set(src);
                                    store.focus.set(k);
                                })
                        }))
                        .child(
                            tab("wsvd", move || kind.get() == Source::Supervisor)
                                .test_id("logs-wsvd")
                                .on_press(move || kind.set(Source::Supervisor)),
                        ),
                )
                // The service's files, when it has more than one to choose.
                .child(dynamic(move || {
                    let list = files.get();
                    if list.len() < 2 {
                        return view().into_element();
                    }
                    segmented()
                        .children(list.into_iter().enumerate().map(|(i, f)| {
                            tab(f.name, move || selected.get() == i)
                                .on_press(move || selected.set(i))
                        }))
                        .into_element()
                })),
        )
        .child(
            card()
                .flex_1()
                .min_h(px(460.0))
                .gap_3()
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap_3()
                        .child(icon(icons::DOCUMENT, 14.0, colors::RING))
                        .child(
                            view()
                                .flex_1()
                                .min_w(px(160.0))
                                .gap(px(2.0))
                                .child(
                                    mono(move || {
                                        path()
                                            .map(|p| wsv_core::fsutil::posix(&p))
                                            .unwrap_or_default()
                                    })
                                    .number_of_lines(1),
                                )
                                .child(
                                    text(move || shown.with(|s| s.info.clone()))
                                        .text_xs()
                                        .text_color(colors::TEXT_FAINT),
                                ),
                        )
                        .child(check("Follow", follow))
                        .child(ibtn(icons::OPEN, "Open file", Variant::Secondary).on_press(
                            move || {
                                if let Some(p) = untracked(path) {
                                    store.open_file(p);
                                }
                            },
                        ))
                        .child(
                            ibtn(icons::FOLDER, "Show in folder", Variant::Secondary).on_press(
                                move || {
                                    if let Some(p) = untracked(path) {
                                        store.show_in_folder(p);
                                    }
                                },
                            ),
                        ),
                )
                .child(
                    well().flex_1().p_0().child(
                        scroll().flex_1().element_ref(&scroller).child(
                            view().p_4().child(
                                mono(move || shown.with(|s| s.text.clone()))
                                    .line_height(nsh_core::LineHeight::Multiple(1.55))
                                    .text_color(colors::TEXT_MUTED)
                                    .test_id("log-text"),
                            ),
                        ),
                    ),
                ),
        )
}

fn read_tail(backend: &dyn Backend, path: PathBuf) -> Shown {
    match backend.tail(&path) {
        Ok(t) => Shown {
            info: format!(
                "{} · {}",
                format_size(t.len),
                if t.truncated {
                    format!("last {LOG_TAIL_LINES} lines")
                } else {
                    "whole file".into()
                }
            ),
            text: t.text,
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Shown {
            text: String::new(),
            info: "No log yet (the file doesn't exist).".into(),
        },
        Err(e) => Shown {
            text: String::new(),
            info: format!("Could not read it: {e}"),
        },
    }
}

/// "812 B", "12.3 KB", "4.0 MB".
fn format_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    let b = bytes as f64;
    if b < KB {
        format!("{bytes} B")
    } else if b < KB * KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{:.1} MB", b / KB / KB)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        assert_eq!(format_size(812), "812 B");
        assert_eq!(format_size(12_600), "12.3 KB");
        assert_eq!(format_size(4 * 1024 * 1024), "4.0 MB");
    }
}
