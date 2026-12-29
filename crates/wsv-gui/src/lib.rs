//! wsv's desktop app (NSH, native Win32 on Windows): a control room of the
//! services and sites with live status, their logs, version installs and switches,
//! sites, the settings (the supervisor, wsvd), and a tray icon that keeps
//! working while the window is closed. While wsvd runs, the status is its
//! push; otherwise the app polls.
//!
//! Everything it does goes through `wsv-core` ([`backend::Core`]), the same
//! code the CLI runs; nothing here shells out to the CLI.
//!
//! Windows only until Phase 7c (the GTK and AppKit backends).
#![cfg(target_os = "windows")]

pub mod backend;
pub mod model;
mod pages;
mod shell;
pub mod store;
mod tray;
mod ui;

pub use ui::theme::{APPEARANCE, tokens};

use backend::Backend;
use nsh_core::desktop::{QuitMode, TitleBarOptions, TitleBarStyle, WindowAttributes};
use nsh_core::element::desktop::{
    WindowRef, current_window, on_reopen, quit, set_quit_mode, window,
};
use nsh_core::prelude::*;
use nsh_core::{Points, Size};
use std::sync::Arc;
use std::time::Duration;
use store::Store;

/// Status every second while the window is shown...
const POLL_EVERY: Duration = Duration::from_secs(1);
/// ...and every this many ticks while only the tray is (5 s); as often,
/// a supervisor that started meanwhile is looked for.
const HIDDEN_TICKS: u32 = 5;
/// How many polls between two looks at the sites: one made or deleted with
/// the CLI shows in the sidebar and the tray menu within a minute.
const SITES_TICKS: u32 = 60;

#[derive(Clone, PartialEq, Props)]
pub struct AppProps {
    /// The key of the app's backend ([`AppProps::new`]).
    #[prop(default)]
    pub backend: u32,
    /// Start in the tray only (`--hidden`, for starting at login).
    #[prop(default)]
    pub hidden: bool,
}

impl AppProps {
    /// Props for an app run by `backend`.
    pub fn new(backend: Arc<dyn Backend>) -> Self {
        Self {
            backend: store::register(backend),
            hidden: false,
        }
    }

    /// The same, starting in the tray only.
    pub fn hidden(mut self, hidden: bool) -> Self {
        self.hidden = hidden;
        self
    }
}

/// The main window's shown state, kept by the root: whether it was ever
/// opened, and its ref once its content rendered.
#[derive(Clone, Copy)]
pub(crate) struct MainWindow {
    open: Signal<bool>,
    window: Stored<Option<WindowRef>>,
}

impl MainWindow {
    /// Shows the window (opening it the first time) and brings it forward.
    pub(crate) fn show(self) {
        match self.window.get() {
            Some(win) => {
                win.show();
                win.restore();
                win.focus();
            }
            None => self.open.set(true),
        }
    }

    /// Whether it is on screen (no window state, as in a test: shown).
    fn visible(self) -> bool {
        untracked(|| self.open.get())
            && self
                .window
                .get()
                .is_none_or(|w| untracked(|| w.state()).is_none_or(|s| s.visible && !s.minimized))
    }
}

/// The root: the store, the status poll, the tray and the main window.
#[component]
pub fn App(props: AppProps) -> impl IntoElement {
    let store = Store::new(props.backend);
    provide_context(store);

    // The app lives in the tray: closing the window hides it (its content
    // and what was typed in it stay), and only the tray menu quits.
    set_quit_mode(QuitMode::Explicit);
    let main = MainWindow {
        open: signal(!props.hidden),
        window: stored(None),
    };
    // A second launch (single instance) brings the window forward.
    on_reopen(move || main.show());

    store.refresh();
    // The sidebar lists the sites.
    store.load_sites();
    // The supervisor, if the settings start it; then its push, if it runs.
    store.start_up();
    // A skipped version stays quiet from the start.
    store.load_settings();
    store.check_update();
    // The uninstaller asks this copy to quit.
    let quit_signal = stored(
        std::env::current_exe()
            .ok()
            .and_then(|exe| wsv_core::platform::QuitSignal::new(exe.parent()?)),
    );
    let tick = stored(0_u32);
    set_interval(POLL_EVERY, move || {
        if quit_signal.with(|s| s.as_ref().is_some_and(|s| s.requested())) {
            quit();
            return;
        }
        let n = tick.with(|t| {
            *t = t.wrapping_add(1);
            *t
        });
        if n.is_multiple_of(SITES_TICKS) {
            store.load_sites();
        }
        // While the supervisor pushes the status, there is nothing to ask.
        if untracked(|| store.pushed.get()) {
            return;
        }
        if main.visible() || n.is_multiple_of(HIDDEN_TICKS) {
            store.refresh();
        }
        // A supervisor started elsewhere (the CLI): listen to it.
        if n.is_multiple_of(HIDDEN_TICKS) {
            store.watch();
        }
    });

    // A release published while the app runs (it lives in the tray for
    // weeks): the feed again every hour on screen, every six in the tray.
    let hours = stored(0_u32);
    set_interval(model::UPDATE_TICK, move || {
        let n = hours.with(|h| {
            *h = h.wrapping_add(1);
            *h
        });
        if model::update_check_due(n, main.visible()) {
            store.check_update_quietly();
        }
    });

    tray::install(store, main);
    main_window(main)
}

/// The app's one window: the shell, drawn up to the top edge under the
/// system's caption buttons (snap layouts included).
fn main_window(main: MainWindow) -> impl IntoElement {
    let mut attributes = WindowAttributes::default();
    attributes.close_on_press = Some(false);
    attributes.min_size = Some(Some(Size::new(Points(760.0), Points(520.0))));
    let mut title_bar = TitleBarOptions::default();
    title_bar.style = TitleBarStyle::Hidden;
    title_bar.height = Some(Points(40.0));
    attributes.title_bar = Some(title_bar);

    window()
        .id("main")
        .title("wsv")
        .default_size(Size::new(Points(960.0), Points(680.0)))
        .restore_bounds(true)
        .attributes(attributes)
        .open(main.open)
        .on_close_press(move |_| {
            if let Some(win) = main.window.get() {
                win.hide();
            }
        })
        .content(move || {
            main.window.replace(Some(current_window()));
            shell::shell()
        })
}
