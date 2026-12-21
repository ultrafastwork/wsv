//! The notification-area icon: a dot colored by the stack's state (green all
//! running, amber some, grey none), a tooltip naming each service's state,
//! and a menu that toggles each service, starts or stops them all, opens
//! the window or quits.

use crate::MainWindow;
use crate::backend::Action;
use crate::model::{Overall, overall, tray_tooltip};
use crate::store::Store;
use crate::ui::theme::{TRAY_NONE, TRAY_OK, TRAY_SOME};
use nsh_core::element::ImageSrc;
use nsh_core::element::desktop::{MenuItem, quit, set_tray, tray};
use nsh_core::prelude::*;
use std::sync::Arc;
use wsv_core::ServiceKind;
use wsv_core::service::State;

/// The icon's size in pixels; the notification area scales it.
const ICON_PX: u32 = 32;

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
    let busy = computed(move || store.busy());
    effect(move || {
        let states = states.get();
        let busy = busy.get();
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
        menu.extend([
            MenuItem::separator(),
            MenuItem::new("Start all")
                .disabled(busy)
                .on_select(move || store.act_all(Action::Start)),
            MenuItem::new("Stop all")
                .disabled(busy)
                .on_select(move || store.act_all(Action::Stop)),
            MenuItem::separator(),
            MenuItem::new("Open wsv").on_select(move || main.show()),
            MenuItem::new("Quit").on_select(quit),
        ]);
        set_tray(
            tray()
                .icon(ImageSrc::rgba(ICON_PX, ICON_PX, icon.clone()))
                .tooltip(tray_tooltip(&states))
                .menu(menu)
                .on_click(move |_| main.show()),
        );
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
