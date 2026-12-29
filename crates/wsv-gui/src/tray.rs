//! The notification-area icon: a dot colored by the stack's state (green all
//! running, amber some, grey none), a tooltip naming each service's state,
//! and a menu that toggles each service, starts or stops them all, opens a
//! site in the browser, opens the window or quits. A newer wsv adds a menu entry and a tooltip line,
//! and a Windows notification while the window is closed.

use crate::MainWindow;
use crate::backend::Action;
use crate::model::{Overall, overall, tray_sites, tray_tooltip};
use crate::store::{Page, Store};
use crate::ui::theme::{TRAY_NONE, TRAY_OK, TRAY_SOME};
use nsh_core::element::ImageSrc;
use nsh_core::element::desktop::{MenuItem, quit, set_tray, tray};
use nsh_core::notifications::Notification;
use nsh_core::prelude::*;
use std::sync::Arc;
use wsv_core::ServiceKind;
use wsv_core::service::State;

/// The icon's size in pixels; the notification area scales it.
const ICON_PX: u32 = 32;
/// The id of the notification of a newer wsv.
const UPDATE_NOTE: &str = "update";

pub(crate) fn install(store: Store, main: MainWindow) {
    let icons = [TRAY_OK, TRAY_SOME, TRAY_NONE].map(dot_pixels);
    // Only what the tray shows: an uptime ticking doesn't rebuild it, and an
    // optional service that isn't installed neither appears nor turns the
    // dot amber.
    let states = computed(move || {
        store.services.with(|list| {
            list.iter()
                .filter(|s| s.shown())
                .map(|s| (s.kind, s.state))
                .collect::<Vec<_>>()
        })
    });
    let sites = computed(move || store.sites.with(|s| tray_sites(&s.list)));
    let busy = computed(move || store.busy());
    let update = computed(move || store.offer().map(|o| o.version));
    let open_updates = move || {
        store.open(Page::Settings);
        main.show();
    };
    announce(store, main, update, open_updates);
    effect(move || {
        let states = states.get();
        let busy = busy.get();
        let update = update.get();
        let (sites, more_sites) = sites.get();
        let icon = match overall(&states) {
            Overall::AllRunning => &icons[0],
            Overall::Some => &icons[1],
            Overall::NoneRunning | Overall::Unknown => &icons[2],
        };
        let mut menu: Vec<MenuItem> = ServiceKind::ALL
            .iter()
            .filter_map(|&kind| {
                let state = states.iter().find(|(k, _)| *k == kind).map(|(_, s)| *s);
                // Before the first status: the core services, disabled.
                if state.is_none() && !kind.is_core() {
                    return None;
                }
                let running = state.is_some_and(|s| s != State::Stopped);
                let action = if running { Action::Stop } else { Action::Start };
                Some(
                    MenuItem::new(kind.display_name())
                        .checked(running)
                        .disabled(busy || state.is_none())
                        .on_select(move || store.act(kind, action)),
                )
            })
            .collect();
        if let Some(v) = &update {
            menu.splice(
                0..0,
                [
                    MenuItem::new(format!("Update to v{v}…")).on_select(open_updates),
                    MenuItem::separator(),
                ],
            );
        }
        menu.extend([
            MenuItem::separator(),
            MenuItem::new("Start all")
                .disabled(busy)
                .on_select(move || store.act_all(Action::Start)),
            MenuItem::new("Stop all")
                .disabled(busy)
                .on_select(move || store.act_all(Action::Stop)),
            MenuItem::separator(),
        ]);
        if !sites.is_empty() {
            let mut items: Vec<MenuItem> = sites
                .into_iter()
                .map(|(label, url)| {
                    MenuItem::new(label).on_select(move || store.open_link(url.clone()))
                })
                .collect();
            if more_sites {
                items.push(MenuItem::separator());
                items.push(MenuItem::new("All sites…").on_select(move || {
                    store.open(Page::Overview);
                    main.show();
                }));
            }
            menu.push(MenuItem::submenu("Sites", items));
        }
        menu.extend([
            MenuItem::new("Open wsv").on_select(move || main.show()),
            MenuItem::new("Quit").on_select(quit),
        ]);
        set_tray(
            tray()
                .icon(ImageSrc::rgba(ICON_PX, ICON_PX, icon.clone()))
                .tooltip(tray_tooltip(&states, update.as_deref()))
                .menu(menu)
                .on_click(move |_| main.show()),
        );
    });
}

/// Tells about a newer wsv with a Windows notification, once per version
/// and only while the window is off screen (on screen, the sidebar says
/// it). Pressing it opens Settings, where the update installs.
fn announce(
    store: Store,
    main: MainWindow,
    update: Memo<Option<String>>,
    open_updates: impl Fn() + Copy + 'static,
) {
    let told = stored(None::<String>);
    effect(move || {
        let Some(version) = update.get() else { return };
        if told.with(|t| t.as_deref() == Some(version.as_str())) {
            return;
        }
        told.replace(Some(version.clone()));
        if main.visible() {
            return;
        }
        let note = Notification::new(
            UPDATE_NOTE,
            format!("wsv {version} is available"),
            format!(
                "This is {}. Open Settings to install it; wsv restarts when you do.",
                wsv_core::VERSION
            ),
        );
        // Under the root: a task of this effect's would end when it reruns.
        store.in_root(|| {
            spawn(async move {
                show_notification(note).await;
            })
        });
    });
    store.in_root(|| {
        spawn(async move {
            loop {
                if next_notification_press().await == UPDATE_NOTE {
                    open_updates();
                }
            }
        })
    });
}

/// A filled circle of `rgb` on a transparent square, with a soft edge.
fn dot_pixels(rgb: [u8; 3]) -> Arc<[u8]> {
    let size = ICON_PX as f32;
    let (center, radius) = (size / 2.0, size * 0.36);
    let mut px = Vec::with_capacity((ICON_PX * ICON_PX * 4) as usize);
    for y in 0..ICON_PX {
        for x in 0..ICON_PX {
            let (dx, dy) = (x as f32 + 0.5 - center, y as f32 + 0.5 - center);
            let distance = (dx * dx + dy * dy).sqrt();
            // 1 inside, 0 outside, a one-pixel ramp across the edge.
            let coverage = (radius + 0.5 - distance).clamp(0.0, 1.0);
            px.extend_from_slice(&[rgb[0], rgb[1], rgb[2], (coverage * 255.0).round() as u8]);
        }
    }
    px.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dot_is_round_and_transparent_outside() {
        let px = dot_pixels([1, 2, 3]);
        assert_eq!(px.len(), (ICON_PX * ICON_PX * 4) as usize);
        let alpha = |x: u32, y: u32| px[((y * ICON_PX + x) * 4 + 3) as usize];
        assert_eq!(alpha(16, 16), 255);
        assert_eq!(alpha(0, 0), 0);
        assert_eq!(alpha(31, 31), 0);
        assert_eq!(&px[0..3], &[1, 2, 3]);
    }
}
