//! The window's layout: the ink backdrop, a sidebar of the screens, the
//! open one beside it, the running job's progress above it and the notices
//! under it. The title bar is the app's own (hidden system bar): a drag
//! strip over the content, the system's caption buttons drawn over it.

use crate::model::{Svc, tally};
use crate::pages;
use crate::store::{Notice, Page, Store, Tone, UpdateState, store};
use crate::ui::{Variant, btn, dot, icon, icons, mono, muted, section, theme as colors};
use nsh_base::progress;
use nsh_core::element::AdaptiveColor;
use nsh_core::element::desktop::title_bar;
use nsh_core::prelude::*;

const SIDEBAR_WIDTH: f32 = 232.0;

pub fn shell() -> impl IntoElement {
    let store = store();
    view()
        .flex_1()
        .flex_row()
        .bg(colors::BG)
        .text_color(colors::TEXT)
        .child(sidebar(store))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .child(drag_strip())
                .child(job_bar(store))
                .child(
                    scroll().flex_1().child(
                        view()
                            .px_8()
                            .pt_6()
                            .pb_8()
                            .gap_6()
                            // One screen at a time; each one's timers and
                            // tasks end when another is chosen.
                            .child(dynamic(move || match store.page.get() {
                                Page::Dashboard => pages::dashboard().into_element(),
                                Page::Sites => pages::sites().into_element(),
                                Page::Stack => pages::stack().into_element(),
                                Page::Logs => pages::logs().into_element(),
                                Page::Settings => pages::settings().into_element(),
                            })),
                    ),
                )
                .child(notices(store)),
        )
}

/// The top of the content under a hidden title bar: it moves the window
/// (double click maximizes). Nothing with the system's title bar.
fn drag_strip() -> impl IntoElement {
    when(
        || title_bar().top.0 > 0.0,
        || {
            view()
                .h(move || px(title_bar().top.0))
                .flex_shrink_0()
                .window_drag(true)
        },
    )
}

fn page_icon(page: Page) -> char {
    match page {
        Page::Dashboard => icons::HOME,
        Page::Sites => icons::GLOBE,
        Page::Stack => icons::LAYERS,
        Page::Logs => icons::DOCUMENT,
        Page::Settings => icons::SETTINGS,
    }
}

fn sidebar(store: Store) -> impl IntoElement {
    view()
        .w(px(SIDEBAR_WIDTH))
        .flex_shrink_0()
        .px_3()
        .pb_4()
        .gap_1()
        .bg(colors::SIDEBAR)
        .border_r_1()
        .border_color(colors::BORDER)
        .child(brand())
        .child(section("Menu").px_3().pb_2())
        .children(Page::ALL.map(|page| nav_item(store, page)))
        .child(view().flex_1())
        .child(stack_summary(store))
}

/// The app's mark, in the title bar's band: it moves the window too. The W
/// sits in a small tile (like the services' tiles) beside the name and the
/// tagline, so the whole reads as one compact logo; without the tagline,
/// nothing said what the app is.
fn brand() -> impl IntoElement {
    view()
        .window_drag(true)
        .min_h(px(64.0))
        .pt(move || px(title_bar().top.0.min(12.0)))
        .px_2()
        .pb_3()
        .mb_2()
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .child(
            view()
                .accessibility_elements_hidden(true)
                .size(px(LOGO_TILE))
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .rounded(px(8.0))
                .bg(colors::RAISED)
                .border_1()
                .border_color(colors::BORDER_STRONG)
                .child(
                    image(LOGO)
                        .w(px(LOGO_WIDTH))
                        .h(px(LOGO_HEIGHT))
                        .flex_shrink_0(),
                ),
        )
        .child(
            view()
                .min_w(px(0.0))
                .gap(px(1.0))
                .child(
                    text("wsv")
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(colors::TEXT),
                )
                .child(
                    text("Web stack for Windows")
                        .text_xs()
                        .text_color(colors::TEXT_MUTED),
                ),
        )
}

/// `assets/wsv-mark.png` (178 × 108 px), as a `data:` URI the build script
/// wrote; drawn at 22 pt wide, so it stays sharp up to 400 % scaling.
const LOGO: &str = include_str!(concat!(env!("OUT_DIR"), "/wsv-mark.uri"));
const LOGO_TILE: f32 = 34.0;
const LOGO_WIDTH: f32 = 22.0;
const LOGO_HEIGHT: f32 = LOGO_WIDTH * 108.0 / 178.0;

fn nav_item(store: Store, page: Page) -> impl IntoElement {
    let on = move || store.page.get() == page;
    let ink = move || {
        if on() {
            colors::TEXT
        } else {
            colors::TEXT_MUTED
        }
    };
    // The open page's icon carries the accent.
    let glyph_ink = move || {
        if on() {
            colors::ACCENT_TEXT
        } else {
            colors::TEXT_MUTED
        }
    };
    nsh_base::button()
        .test_id(&format!("nav-{}", page.title().to_lowercase()))
        .h(px(36.0))
        .px_3()
        .flex_row()
        .items_center()
        .gap_3()
        .rounded(px(6.0))
        .transition()
        .selected(on)
        .hover(|s| s.bg(colors::SURFACE_HOVER))
        .selected_style(|s| s.bg(colors::SELECTED))
        .focus_visible(|s| s.outline(px(2.0)).outline_color(colors::RING))
        .on_press(move || store.page.set(page))
        .child(icon(page_icon(page), 15.0, glyph_ink))
        .child(
            text(page.title())
                .text_sm()
                .font_weight(FontWeight::MEDIUM)
                .text_color(ink),
        )
}

/// How much of the stack runs, at the sidebar's foot, and the version.
fn stack_summary(store: Store) -> impl IntoElement {
    let counts = computed(move || store.services.with(|list: &Vec<Svc>| tally(list)));
    view()
        .px_3()
        .pt_3()
        .gap_1()
        .border_t_1()
        .border_color(colors::BORDER)
        .child(dynamic(move || {
            let (running, total) = counts.get();
            let tone = match (running, total) {
                (_, 0) | (0, _) => colors::IDLE,
                (r, t) if r == t => colors::OK,
                _ => colors::WARN,
            };
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .child(dot(tone))
                .child(
                    text(if total == 0 {
                        "Checking…".to_owned()
                    } else {
                        format!("{running}/{total} running")
                    })
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(colors::TEXT),
                )
                .into_element()
        }))
        .child(
            text(format!("wsv v{}", wsv_core::VERSION))
                .text_xs()
                .text_color(colors::TEXT_FAINT),
        )
        // A newer wsv: a link to Settings, where it installs.
        .child(dynamic(move || match store.update.get() {
            UpdateState::Available(o) => nsh_base::button()
                .test_id("update-available")
                .on_press(move || store.page.set(Page::Settings))
                .child(
                    text(format!("Update to v{} →", o.version))
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(colors::ACCENT_TEXT),
                )
                .into_element(),
            _ => view().into_element(),
        }))
}

fn job_bar(store: Store) -> impl IntoElement {
    when(
        move || store.job.with(Option::is_some),
        move || {
            let job = store.job;
            let fraction = move || job.with(|j| j.as_ref().and_then(|j| j.fraction));
            view()
                .test_id("job")
                .mx_8()
                .mt_4()
                .p_4()
                .gap_3()
                .rounded(px(8.0))
                .bg(colors::SURFACE)
                .border_1()
                .border_color(colors::BORDER)
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_3()
                        .child(icon(icons::REFRESH, 14.0, colors::RING))
                        .child(
                            text(move || {
                                job.with(|j| {
                                    j.as_ref().map(|j| j.title.clone()).unwrap_or_default()
                                })
                            })
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors::TEXT),
                        )
                        .child(muted(move || {
                            job.with(|j| j.as_ref().map(|j| j.step.clone()).unwrap_or_default())
                        })),
                )
                .child(
                    progress()
                        .value(move || fraction().unwrap_or(0.0) * 100.0)
                        .indeterminate(move || fraction().is_none())
                        .accessibility_label("Progress")
                        .track_style(|s| s.h(px(4.0)).rounded_full().bg(colors::CONTROL_HOVER))
                        .indicator_style(|s| s.h_full().rounded_full().bg(colors::ACCENT_LINE)),
                )
        },
    )
}

fn tone_of(tone: Tone) -> (AdaptiveColor, char) {
    match tone {
        Tone::Success => (colors::OK, icons::CHECK),
        Tone::Warning => (colors::WARN, icons::WARNING),
        Tone::Error => (colors::BAD, icons::ERROR),
    }
}

fn notices(store: Store) -> impl IntoElement {
    view().px_8().gap_2().child(each(
        store.notices,
        |n: &Notice| n.id,
        move |n, _| {
            let n = n.get_untracked();
            let id = n.id;
            let (tone, glyph) = tone_of(n.tone);
            view()
                .test_id(&format!("notice-{id}"))
                .mb_3()
                .p_4()
                .flex_row()
                .items_start()
                .gap_3()
                .rounded(px(8.0))
                // Opaque: it reads over anything scrolled under it.
                .bg(colors::SURFACE)
                .border_1()
                .border_color(tone.opacity(0.32))
                .child(
                    view()
                        .size(px(28.0))
                        .flex_shrink_0()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .bg(tone.opacity(0.15))
                        .child(icon(glyph, 13.0, tone)),
                )
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .gap_1()
                        .pt(px(4.0))
                        .child(
                            text(n.message.clone())
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(colors::TEXT),
                        )
                        .children(n.notes.iter().map(|line| muted(line.clone())))
                        .children(
                            n.hint
                                .clone()
                                .map(|h| mono(format!("fix: {h}")).text_color(tone)),
                        ),
                )
                .child(btn("Dismiss", Variant::Ghost).on_press(move || store.dismiss(id)))
        },
    ))
}
