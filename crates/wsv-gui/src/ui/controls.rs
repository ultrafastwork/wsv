//! The styled controls every screen is built from. `nsh_base` brings the
//! behavior (focus, keyboard, roles); the look is set once, here.

use super::theme as colors;
use nsh_base::{ButtonElement, CheckboxElement, Input, button, checkbox, input, theme};
use nsh_core::element::AdaptiveColor;
use nsh_core::prelude::*;
use wsv_core::ServiceKind;

/// When the theme names no monospaced font: Windows' own.
const MONO_FALLBACK: &str = "Consolas";
/// Windows 11's icon font: native glyphs, no image files.
const ICON_FONT: &str = "Segoe Fluent Icons";
/// Corners of controls (buttons, fields) and of cards.
const CONTROL_RADIUS: f32 = 6.0;
const CARD_RADIUS: f32 = 8.0;

/// Glyphs of [`ICON_FONT`].
pub mod icons {
    pub const HOME: char = '\u{E80F}';
    pub const DOCUMENT: char = '\u{E8A5}';
    pub const PACKAGE: char = '\u{E7B8}';
    pub const GLOBE: char = '\u{E774}';
    pub const PLAY: char = '\u{E768}';
    pub const STOP: char = '\u{E71A}';
    pub const REFRESH: char = '\u{E72C}';
    pub const ADD: char = '\u{E710}';
    pub const DELETE: char = '\u{E74D}';
    pub const FOLDER: char = '\u{E838}';
    pub const OPEN: char = '\u{E8A7}';
    pub const DOWNLOAD: char = '\u{E896}';
    pub const CHECK: char = '\u{E73E}';
    pub const WARNING: char = '\u{E7BA}';
    pub const ERROR: char = '\u{EA39}';
    pub const CLOSE: char = '\u{E711}';
    pub const LOCK: char = '\u{E72E}';
    pub const SWITCH: char = '\u{E8AB}';
    pub const HEALTH: char = '\u{E9D9}';
    pub const CHEVRON_DOWN: char = '\u{E70D}';
    pub const CHEVRON_RIGHT: char = '\u{E76C}';
    pub const CODE: char = '\u{E943}';
    pub const SETTINGS: char = '\u{E713}';
    pub const EDIT: char = '\u{E70F}';
    /// A shield: the supervisor, which keeps the services up.
    pub const SHIELD: char = '\u{EA18}';
    /// Layers: the stack (its services and their versions).
    pub const LAYERS: char = '\u{E81E}';
}

/// A card's header: a monogram, a title over a line, a pill at the end.
pub fn card_header(
    mark: &'static str,
    title: &'static str,
    caption: &'static str,
    pill: impl IntoElement,
) -> View {
    view()
        .flex_row()
        .items_center()
        .gap_3()
        .child(monogram(mark, 44.0))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .gap(px(2.0))
                .child(
                    text(title)
                        .text_base()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(colors::TEXT),
                )
                .child(text(caption).text_xs().text_color(colors::TEXT_MUTED)),
        )
        .child(pill)
}

/// A line to heed, on a tinted band with an icon.
pub fn warning(line: String, tone: AdaptiveColor) -> View {
    view()
        .flex_row()
        .items_start()
        .gap_2()
        .p_3()
        .rounded(px(8.0))
        .bg(tone.opacity(0.08))
        .child(icon(icons::WARNING, 12.0, tone).pt(px(3.0)))
        .child(text(line).flex_1().text_sm().text_color(tone))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Variant {
    /// The main action of a group: the violet accent.
    Primary,
    /// An ordinary action: a dark button with a hairline.
    Secondary,
    /// Destroys something.
    Danger,
    /// A quiet action with no surface of its own (dismiss, close).
    Ghost,
}

/// A decorative glyph: screen readers skip it (the label says it all).
pub fn icon(glyph: char, size: f32, color: impl IntoReactive<AdaptiveColor>) -> View {
    view()
        .accessibility_elements_hidden(true)
        .items_center()
        .justify_center()
        .child(
            text(glyph.to_string())
                .font_family(ICON_FONT)
                .text_size(px(size))
                .text_color(color),
        )
}

fn button_base() -> ButtonElement {
    button()
        .h(px(32.0))
        .px_4()
        .flex_row()
        .items_center()
        .justify_center()
        .gap_2()
        .rounded(px(CONTROL_RADIUS))
        .transition()
        // Keyboard focus only (not clicks): the one outline kept, for
        // accessibility.
        .focus_visible(|s| s.outline(px(2.0)).outline_color(colors::RING))
        .active(|s| s.opacity(0.75))
        .disabled_style(|s| s.opacity(0.38))
}

fn styled(base: ButtonElement, variant: Variant) -> (ButtonElement, AdaptiveColor) {
    match variant {
        Variant::Primary => (
            base.bg(colors::ACCENT)
                .border_1()
                .border_color(colors::ACCENT_LINE)
                .hover(|s| s.bg(colors::ACCENT_HOVER)),
            colors::ON_ACCENT,
        ),
        Variant::Secondary => (
            base.bg(colors::CONTROL)
                .border_1()
                .border_color(colors::BORDER_STRONG)
                .hover(|s| {
                    s.bg(colors::CONTROL_HOVER)
                        .border_color(colors::BORDER_HOVER)
                }),
            colors::TEXT,
        ),
        Variant::Danger => (
            base.bg(colors::BAD.opacity(0.08))
                .border_1()
                .border_color(colors::BAD.opacity(0.32))
                .hover(|s| s.bg(colors::BAD.opacity(0.16))),
            colors::BAD,
        ),
        Variant::Ghost => (
            base.px_3().hover(|s| s.bg(colors::CONTROL_HOVER)),
            colors::TEXT_MUTED,
        ),
    }
}

/// A button with a text label. Add `.disabled(..)`, `.test_id(..)` and
/// `.on_press(..)` at the call site.
pub fn btn(label: impl IntoReactive<SharedString>, variant: Variant) -> ButtonElement {
    let (base, ink) = styled(button_base(), variant);
    base.child(
        text(label)
            .text_sm()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(ink),
    )
}

/// [`btn`] with a glyph before its label.
pub fn ibtn(
    glyph: char,
    label: impl IntoReactive<SharedString>,
    variant: Variant,
) -> ButtonElement {
    let (base, ink) = styled(button_base().pl_3(), variant);
    base.child(icon(glyph, 13.0, ink)).child(
        text(label)
            .text_sm()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(ink),
    )
}

/// A quiet square button with a glyph only: `label` is what screen readers
/// say, and the tooltip it shows while the pointer rests on it. `build`
/// adds the test id and the action to the button.
pub fn icon_btn(
    glyph: char,
    label: &'static str,
    build: impl FnOnce(ButtonElement) -> ButtonElement,
) -> View {
    let (base, ink) = styled(button_base(), Variant::Ghost);
    let bubble = view()
        .px_2()
        .py_1()
        .rounded(px(CONTROL_RADIUS))
        .bg(colors::RAISED)
        .border_1()
        .border_color(colors::BORDER_STRONG)
        .child(text(label).text_xs().text_color(colors::TEXT));
    view().tooltip(bubble.into_element()).child(build(
        base.w(px(32.0))
            .px_0()
            .accessibility_label(label)
            .child(icon(glyph, 14.0, ink)),
    ))
}

/// One choice of a segmented control ([`segmented`]): lit while `selected`.
pub fn tab(
    label: impl IntoReactive<SharedString>,
    selected: impl Fn() -> bool + Copy + 'static,
) -> ButtonElement {
    button()
        .h(px(28.0))
        .px_3()
        .flex_row()
        .items_center()
        .justify_center()
        .rounded(px(CONTROL_RADIUS - 1.0))
        .transition()
        .hover(|s| s.bg(colors::CONTROL))
        .focus_visible(|s| s.outline(px(2.0)).outline_color(colors::RING))
        .selected(selected)
        .selected_style(|s| s.bg(colors::CONTROL_HOVER))
        .child(
            text(label)
                .text_sm()
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || {
                    if selected() {
                        colors::TEXT
                    } else {
                        colors::TEXT_MUTED
                    }
                }),
        )
}

/// The tray of a segmented control: a row of [`tab`]s.
pub fn segmented() -> View {
    view()
        .flex_row()
        .flex_wrap()
        .self_start()
        .gap_1()
        .p(px(3.0))
        .rounded(px(CONTROL_RADIUS + 2.0))
        .bg(colors::FIELD)
        .border_1()
        .border_color(colors::BORDER)
}

/// A text field. `value` is its owner's; typing writes it.
pub fn field(placeholder: &'static str, value: Signal<String>) -> Input {
    input()
        .value(move || value.get())
        .on_change(move |text: &str| value.set(text.to_owned()))
        .placeholder(placeholder)
        // What screen readers (and UI Automation) call the field.
        .label(placeholder)
        .placeholder_color(|| color(colors::TEXT_FAINT))
        .caret_color(|| color(colors::ACCENT_TEXT))
        .h(px(36.0))
        .px_3()
        .text_sm()
        .text_color(colors::TEXT)
        .bg(colors::FIELD)
        .border_1()
        .border_color(colors::BORDER_STRONG)
        .rounded(px(CONTROL_RADIUS))
        .transition()
        .hover(|s| s.border_color(colors::BORDER_HOVER))
        // Focus lights the field's hairline in the accent.
        .focus(|s| s.border_color(colors::ACCENT_LINE))
}

/// A labelled field in a form: the label above it.
pub fn labelled(label: &'static str, control: impl IntoElement) -> View {
    view()
        .gap_2()
        .flex_1()
        .min_w(px(200.0))
        .child(
            text(label)
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(colors::TEXT_MUTED),
        )
        .child(control)
}

/// A check box with its label; pressing either toggles `value`.
pub fn check(label: impl IntoReactive<SharedString>, value: Signal<bool>) -> CheckboxElement {
    checkbox()
        .checked(value)
        .on_change(move |next: &bool| value.set(*next))
        .flex_row()
        .items_center()
        .gap_2()
        .py_1()
        .focus_visible(|s| s.outline(px(2.0)).outline_color(colors::RING))
        .indicator_style(|s| {
            s.size(px(18.0))
                .items_center()
                .justify_center()
                .rounded(px(4.0))
                .bg(colors::CONTROL)
                .border_1()
                .border_color(colors::BORDER_HOVER)
                .checked(|s| s.bg(colors::ACCENT).border_color(colors::ACCENT_LINE))
        })
        // A glyph screen readers skip: they say only the label.
        .indicator(
            icon(icons::CHECK, 11.0, colors::ON_ACCENT)
                .style_when(move || !value.get(), |s| s.hidden()),
        )
        .child(text(label).text_sm().text_color(colors::TEXT))
}

/// A card: the surface each block of a screen sits on, edged by a hairline.
pub fn card() -> View {
    view()
        .p_5()
        .gap_4()
        .rounded(px(CARD_RADIUS))
        .bg(colors::SURFACE)
        .border_1()
        .border_color(colors::BORDER)
}

/// A screen's summary: a card like the others (the accent stays on its
/// main button).
pub fn hero() -> View {
    card().p_6()
}

/// A screen's heading and a short line under it.
pub fn heading(title: &'static str, subtitle: impl IntoReactive<SharedString>) -> View {
    view()
        .gap_1()
        .child(
            text(title)
                .text_2xl()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(colors::TEXT),
        )
        .child(text(subtitle).text_sm().text_color(colors::TEXT_MUTED))
}

/// A small capitals label over a group.
pub fn section(label: &'static str) -> Text {
    text(label)
        .text_xs()
        .uppercase()
        .letter_spacing(px(1.2))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(colors::TEXT_FAINT)
}

/// Quiet secondary text.
pub fn muted(content: impl IntoReactive<SharedString>) -> Text {
    text(content).text_sm().text_color(colors::TEXT_MUTED)
}

/// A small pill: a version's state, a site's kind.
pub fn badge(label: impl IntoReactive<SharedString>, tone: AdaptiveColor) -> View {
    view()
        .self_start()
        .px_2()
        .py(px(1.0))
        .rounded_full()
        .bg(tone.opacity(0.08))
        .border_1()
        .border_color(tone.opacity(0.28))
        .child(
            text(label)
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(tone),
        )
}

/// A pill with a dot: a service's state.
pub fn status_pill(label: impl IntoReactive<SharedString>, tone: AdaptiveColor) -> View {
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .px_3()
        .py(px(3.0))
        .rounded_full()
        .bg(tone.opacity(0.08))
        .border_1()
        .border_color(tone.opacity(0.28))
        .child(dot(tone))
        .child(
            text(label)
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tone),
        )
}

/// A colored dot.
pub fn dot(tone: AdaptiveColor) -> View {
    view().size(px(8.0)).rounded_full().bg(tone)
}

/// A service's app tile: its monogram.
pub fn tile(kind: ServiceKind, size: f32) -> View {
    let mark = match kind {
        ServiceKind::Nginx => "NG",
        ServiceKind::Php => "PHP",
        ServiceKind::Mysql => "MY",
        ServiceKind::Redis => "RD",
        ServiceKind::Valkey => "VK",
        ServiceKind::Mailpit => "MP",
    };
    monogram(mark, size)
}

/// Violet letters on a dark square with a hairline: an app tile, a site's.
pub fn monogram(mark: impl IntoReactive<SharedString>, size: f32) -> View {
    view()
        .accessibility_elements_hidden(true)
        .size(px(size))
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .rounded(px(CONTROL_RADIUS))
        .bg(colors::RAISED)
        .border_1()
        .border_color(colors::BORDER_STRONG)
        .child(
            text(mark)
                .text_size(px(size * 0.3))
                .font_weight(FontWeight::BOLD)
                .letter_spacing(px(0.4))
                .text_color(colors::ACCENT_TEXT),
        )
}

/// Monospaced text: commands, paths, log lines.
pub fn mono(content: impl IntoReactive<SharedString>) -> Text {
    text(content)
        .text_xs()
        .font_family(move || {
            theme()
                .font_mono
                .clone()
                .unwrap_or_else(|| MONO_FALLBACK.into())
        })
        .text_color(colors::TEXT)
}

/// A sunken area for long text: the log, a command's output.
pub fn well() -> View {
    view()
        .p_3()
        .rounded(px(CONTROL_RADIUS))
        .bg(colors::WELL)
        .border_1()
        .border_color(colors::BORDER)
}
