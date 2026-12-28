//! The styled controls every screen is built from. `nsh_base` brings the
//! behavior (focus, keyboard, roles); the look is set once, here, from the
//! colors and sizes of [`super::theme`].

use super::theme::{self as colors, size};
use nsh_base::{ButtonElement, CheckboxElement, Input, button, checkbox, input, theme};
use nsh_core::element::AdaptiveColor;
use nsh_core::prelude::*;
use wsv_core::ServiceKind;

/// When the theme names no monospaced font: Windows' own.
const MONO_FALLBACK: &str = "Consolas";
/// Windows 11's icon font: native glyphs, no image files.
const ICON_FONT: &str = "Segoe Fluent Icons";
const CONTROL_RADIUS: f32 = size::BUTTON_RADIUS;
const CARD_RADIUS: f32 = size::CARD_RADIUS;

/// Glyphs of [`ICON_FONT`].
pub mod icons {
    pub const DOCUMENT: char = '\u{E8A5}';
    pub const PACKAGE: char = '\u{E7B8}';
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
    pub const HEALTH: char = '\u{E9D9}';
    pub const CHEVRON_DOWN: char = '\u{E70D}';
    pub const CHEVRON_RIGHT: char = '\u{E76C}';
    pub const SETTINGS: char = '\u{E713}';
    pub const EDIT: char = '\u{E70F}';
    pub const COPY: char = '\u{E8C8}';
    pub const MORE: char = '\u{E712}';
    /// Four tiles: the Overview.
    pub const GRID: char = '\u{F0E2}';
    /// The WordPress admin (a person's dashboard).
    pub const ADMIN: char = '\u{E77B}';
    /// A shield: the supervisor, which keeps the services up.
    pub const SHIELD: char = '\u{EA18}';
}

/// A line to heed, on a tinted band with an icon.
pub fn warning(line: String, tone: AdaptiveColor) -> View {
    view()
        .flex_row()
        .items_start()
        .gap_2()
        .p_3()
        .rounded(px(CONTROL_RADIUS))
        .bg(tone.opacity(size::TINT_FILL))
        .border_1()
        .border_color(tone.opacity(size::TINT_LINE * 0.7))
        .child(icon(icons::WARNING, 12.0, tone).pt(px(3.0)))
        .child(text(line).flex_1().text_size(px(13.0)).text_color(tone))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Variant {
    /// The one main action of a view: the violet accent.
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

/// [`icon`] turning: something is in progress.
pub fn spinner(size: f32, color: impl IntoReactive<AdaptiveColor>) -> View {
    icon(icons::REFRESH, size, color).animate_spin()
}

fn button_base(height: f32, pad_x: f32) -> ButtonElement {
    button()
        .h(px(height))
        .px(px(pad_x))
        .flex_shrink_0()
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(7.0))
        .rounded(px(CONTROL_RADIUS))
        .border_1()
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
                .border_color(colors::ACCENT_LINE)
                .hover(|s| s.bg(colors::ACCENT_HOVER)),
            colors::ON_ACCENT,
        ),
        Variant::Secondary => (
            base.bg(colors::CONTROL)
                .border_color(colors::BORDER_STRONG)
                .hover(|s| {
                    s.bg(colors::CONTROL_HOVER)
                        .border_color(colors::BORDER_HOVER)
                }),
            colors::TEXT,
        ),
        Variant::Danger => (
            base.bg(colors::BAD.opacity(0.0))
                .border_color(colors::BAD.opacity(size::TINT_LINE))
                .hover(|s| s.bg(colors::BAD.opacity(0.10))),
            colors::BAD,
        ),
        Variant::Ghost => (
            base.border_color(colors::BORDER.opacity(0.0))
                .hover(|s| s.bg(colors::CONTROL_HOVER)),
            colors::TEXT_MUTED,
        ),
    }
}

fn label_text(label: impl IntoReactive<SharedString>, text_size: f32, ink: AdaptiveColor) -> Text {
    text(label)
        .text_size(px(text_size))
        .font_weight(FontWeight::MEDIUM)
        .number_of_lines(1)
        .text_color(ink)
}

/// A button with a text label. Add `.disabled(..)`, `.test_id(..)` and
/// `.on_press(..)` at the call site.
pub fn btn(label: impl IntoReactive<SharedString>, variant: Variant) -> ButtonElement {
    let (base, ink) = styled(
        button_base(size::BUTTON_HEIGHT, size::BUTTON_PAD_X),
        variant,
    );
    base.child(label_text(label, size::BUTTON_TEXT, ink))
}

/// [`btn`] with a glyph before its label.
pub fn ibtn(
    glyph: char,
    label: impl IntoReactive<SharedString>,
    variant: Variant,
) -> ButtonElement {
    let (base, ink) = styled(
        button_base(size::BUTTON_HEIGHT, size::BUTTON_PAD_X - 1.0),
        variant,
    );
    base.child(icon(glyph, 13.0, ink))
        .child(label_text(label, size::BUTTON_TEXT, ink))
}

/// A small button (26 high), in rows and card headers.
pub fn btn_sm(label: impl IntoReactive<SharedString>, variant: Variant) -> ButtonElement {
    let (base, ink) = styled(
        button_base(size::BUTTON_SMALL_HEIGHT, size::BUTTON_SMALL_PAD_X),
        variant,
    );
    base.child(label_text(label, size::BUTTON_SMALL_TEXT, ink))
}

/// [`btn_sm`] with a glyph before its label.
pub fn ibtn_sm(
    glyph: char,
    label: impl IntoReactive<SharedString>,
    variant: Variant,
) -> ButtonElement {
    let (base, ink) = styled(
        button_base(size::BUTTON_SMALL_HEIGHT, size::BUTTON_SMALL_PAD_X).gap(px(5.0)),
        variant,
    );
    base.child(icon(glyph, 11.0, ink))
        .child(label_text(label, size::BUTTON_SMALL_TEXT, ink))
}

/// A tooltip's bubble.
pub fn bubble(label: impl IntoReactive<SharedString>) -> View {
    view()
        .px_2()
        .py_1()
        .rounded(px(CONTROL_RADIUS))
        .bg(colors::CONTROL)
        .border_1()
        .border_color(colors::BORDER_HOVER)
        .child(text(label).text_xs().text_color(colors::TEXT))
}

/// A quiet square button with a glyph only: `label` is what screen readers
/// say, and the tooltip it shows while the pointer rests on it. `build`
/// adds the test id and the action to the button.
pub fn icon_btn(
    glyph: char,
    label: &'static str,
    build: impl FnOnce(ButtonElement) -> ButtonElement,
) -> View {
    icon_btn_sized(glyph, label, size::ICON_BUTTON, build)
}

/// [`icon_btn`] of a given side: 22 in a sidebar row, 20 by a group label.
pub fn icon_btn_sized(
    glyph: char,
    label: &'static str,
    side: f32,
    build: impl FnOnce(ButtonElement) -> ButtonElement,
) -> View {
    let (base, ink) = styled(button_base(side, 0.0), Variant::Ghost);
    view().tooltip(bubble(label).into_element()).child(build(
        base.w(px(side))
            .accessibility_label(label)
            .child(icon(glyph, (side * 0.48).round(), ink)),
    ))
}

/// One choice of a segmented control ([`segmented`]): lit while `selected`.
pub fn tab(
    label: impl IntoReactive<SharedString>,
    selected: impl Fn() -> bool + Copy + 'static,
) -> ButtonElement {
    button()
        .h(px(26.0))
        .px(px(10.0))
        .flex_row()
        .items_center()
        .justify_center()
        .rounded(px(CONTROL_RADIUS - 1.0))
        .transition()
        .hover(|s| s.bg(colors::CONTROL))
        .focus_visible(|s| s.outline(px(2.0)).outline_color(colors::RING))
        .selected(selected)
        .selected_style(|s| s.bg(colors::SELECTED))
        .child(
            text(label)
                .text_size(px(13.0))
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
        .gap(px(2.0))
        .p(px(2.0))
        .rounded(px(CONTROL_RADIUS + 1.0))
        .bg(colors::FIELD)
        .border_1()
        .border_color(colors::BORDER_STRONG)
}

/// An on/off switch (HTTPS): the accent while on. `build` adds the test id
/// and the action.
pub fn toggle(
    on: impl Fn() -> bool + Copy + 'static,
    label: &'static str,
    build: impl FnOnce(ButtonElement) -> ButtonElement,
) -> ButtonElement {
    build(
        button()
            .w(px(34.0))
            .h(px(20.0))
            .flex_shrink_0()
            .rounded_full()
            .accessibility_label(label)
            .selected(on)
            .bg(move || {
                if on() {
                    colors::ACCENT
                } else {
                    colors::BORDER_HOVER
                }
            })
            .transition()
            .focus_visible(|s| s.outline(px(2.0)).outline_color(colors::RING))
            .disabled_style(|s| s.opacity(0.38))
            .child(
                view()
                    .absolute()
                    .top(px(3.0))
                    .left(move || px(if on() { 17.0 } else { 3.0 }))
                    .size(px(14.0))
                    .rounded_full()
                    .bg(move || {
                        if on() {
                            colors::ON_ACCENT
                        } else {
                            colors::TEXT_MUTED
                        }
                    }),
            ),
    )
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
        .h(px(34.0))
        .px(px(10.0))
        .text_size(px(13.0))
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
        .child(text(label).text_size(px(13.0)).text_color(colors::TEXT))
}

/// A card without padding: a [`card_head`] over rows ([`kv_row`])
/// that run to its edges, hairlines between.
pub fn panel() -> View {
    view()
        .rounded(px(CARD_RADIUS))
        .bg(colors::SURFACE)
        .border_1()
        .border_color(colors::BORDER)
}

/// A card's header: its title, then `extra` at the end; a hairline under it.
pub fn card_head(title: impl IntoReactive<SharedString>, extra: impl IntoElement) -> View {
    view()
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .py(px(size::CARD_HEAD_PAD.0))
        .px(px(size::CARD_HEAD_PAD.1))
        .min_h(px(53.0))
        .border_b_1()
        .border_color(colors::BORDER)
        .child(
            text(title)
                .flex_1()
                .text_size(px(size::CARD_TITLE))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(colors::TEXT),
        )
        .child(extra)
}

/// One setting (or a few lines about one thing) in a card of Settings:
/// a [`setting`], then its details if any. Space alone tells rows apart.
pub fn setting_item() -> View {
    view().py(px(size::SETTING_PAD)).gap_3()
}

/// A setting's line: its title over what it says, its control at the end
/// (under them when both don't fit).
pub fn setting(
    title: impl IntoReactive<SharedString>,
    about: impl IntoElement,
    control: impl IntoElement,
) -> View {
    view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_3()
        .child(
            view()
                .flex_1()
                .min_w(px(size::SETTING_TEXT_MIN))
                .gap(px(3.0))
                .child(
                    text(title)
                        .text_size(px(size::CARD_TITLE))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(colors::TEXT),
                )
                .child(about),
        )
        .child(control)
}

/// The small text under a setting's title.
pub fn setting_caption(content: impl IntoReactive<SharedString>) -> Text {
    text(content)
        .text_size(px(12.0))
        .text_color(colors::TEXT_FAINT)
}

/// A label, its value, and an action at the end, in a [`panel`].
pub fn kv_row(
    first: bool,
    label: impl IntoReactive<SharedString>,
    value: impl IntoElement,
    action: impl IntoElement,
) -> View {
    let row = view()
        .grid()
        .grid_template_columns(format!("{}px minmax(0, 1fr) auto", size::KV_LABEL))
        .items_center()
        .gap_3()
        .min_h(px(54.0))
        .py(px(11.0))
        .px(px(size::CARD_ROW_PAD.1))
        .child(
            text(label)
                .text_size(px(13.0))
                .text_color(colors::TEXT_MUTED),
        )
        .child(view().min_w(px(0.0)).child(value))
        .child(view().flex_row().items_center().gap_2().child(action));
    if first {
        row
    } else {
        row.border_t_1().border_color(colors::BORDER)
    }
}

/// A small capitals label over a group (forms).
pub fn section(label: &'static str) -> Text {
    text(label)
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(colors::TEXT_MUTED)
}

/// Quiet secondary text.
pub fn muted(content: impl IntoReactive<SharedString>) -> Text {
    text(content)
        .text_size(px(13.0))
        .text_color(colors::TEXT_MUTED)
}

/// A pill: a state, a kind, a count. 22 high, tinted by `tone`.
pub fn pill(label: impl IntoReactive<SharedString>, tone: AdaptiveColor) -> View {
    view()
        .self_center()
        .flex_shrink_0()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .h(px(size::PILL_HEIGHT))
        .px(px(9.0))
        .rounded_full()
        .bg(tone.opacity(size::TINT_FILL))
        .border_1()
        .border_color(tone.opacity(size::TINT_LINE))
        .child(
            text(label)
                .text_size(px(size::PILL_TEXT))
                .font_weight(FontWeight::MEDIUM)
                .number_of_lines(1)
                .text_color(tone),
        )
}

/// A plain pill: a hairline, muted text (a site's kind).
pub fn plain_pill(label: impl IntoReactive<SharedString>) -> View {
    view()
        .self_center()
        .flex_shrink_0()
        .flex_row()
        .items_center()
        .h(px(size::PILL_HEIGHT))
        .px(px(9.0))
        .rounded_full()
        .border_1()
        .border_color(colors::BORDER_STRONG)
        .child(
            text(label)
                .text_size(px(size::PILL_TEXT))
                .font_weight(FontWeight::MEDIUM)
                .number_of_lines(1)
                .text_color(colors::TEXT_MUTED),
        )
}

/// A tag: the accent's text in a hairline (a site's WordPress version).
pub fn tag(label: impl IntoReactive<SharedString>) -> View {
    view()
        .flex_shrink_0()
        .px(px(7.0))
        .py(px(1.0))
        .rounded_full()
        .border_1()
        .border_color(colors::BORDER_STRONG)
        .child(
            text(label)
                .text_size(px(11.0))
                .text_color(colors::ACCENT_TEXT),
        )
}

/// A pill with a dot: a state.
pub fn status_pill(label: impl IntoReactive<SharedString>, tone: AdaptiveColor) -> View {
    view()
        .self_center()
        .flex_shrink_0()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .h(px(size::PILL_HEIGHT))
        .px(px(9.0))
        .rounded_full()
        .bg(tone.opacity(size::TINT_FILL))
        .border_1()
        .border_color(tone.opacity(size::TINT_LINE))
        .child(dot(tone).size(px(7.0)))
        .child(
            text(label)
                .text_size(px(size::PILL_TEXT))
                .font_weight(FontWeight::MEDIUM)
                .number_of_lines(1)
                .text_color(tone),
        )
}

/// A colored dot.
pub fn dot(tone: AdaptiveColor) -> View {
    view().size(px(8.0)).flex_shrink_0().rounded_full().bg(tone)
}

/// A dot drawn as a ring: nothing there (not installed).
pub fn ring_dot(tone: AdaptiveColor) -> View {
    view()
        .size(px(8.0))
        .flex_shrink_0()
        .rounded_full()
        .border(px(1.5))
        .border_color(tone)
        .bg(colors::SIDEBAR.opacity(0.0))
}

/// A key's name in a menu: `Ctrl O`.
pub fn kbd(keys: &'static str) -> View {
    view()
        .flex_shrink_0()
        .px(px(5.0))
        .rounded(px(4.0))
        .border_1()
        .border_color(colors::BORDER_STRONG)
        .child(
            mono(keys)
                .text_size(px(11.0))
                .text_color(colors::TEXT_FAINT),
        )
}

/// A service's app tile: its monogram.
pub fn tile(kind: ServiceKind, size: f32) -> View {
    monogram(service_mark(kind), size)
}

/// A service's two or three letters.
pub fn service_mark(kind: ServiceKind) -> &'static str {
    match kind {
        ServiceKind::Nginx => "NG",
        ServiceKind::Php => "PHP",
        ServiceKind::Mysql => "MY",
        ServiceKind::Redis => "RD",
        ServiceKind::Valkey => "VK",
        ServiceKind::Mailpit => "MP",
    }
}

/// A site's two letters: `client-shop` → `CS`, `blog` → `BL`.
pub fn site_mark(name: &str) -> String {
    let parts: Vec<&str> = name
        .split(['-', '_', '.', ' '])
        .filter(|p| !p.is_empty())
        .collect();
    let mark: String = match parts.as_slice() {
        [a, b, ..] => a.chars().take(1).chain(b.chars().take(1)).collect(),
        _ => name
            .chars()
            .filter(|c| c.is_alphanumeric())
            .take(2)
            .collect(),
    };
    mark.to_uppercase()
}

/// Violet letters on a dark square with a hairline: an app tile, a site's.
pub fn monogram(mark: impl IntoReactive<SharedString>, size: f32) -> View {
    let radius = if size <= 24.0 { 5.0 } else { CARD_RADIUS };
    view()
        .accessibility_elements_hidden(true)
        .size(px(size))
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .rounded(px(radius))
        .bg(colors::RAISED)
        .border_1()
        .border_color(colors::BORDER_STRONG)
        .child(
            text(mark)
                .text_size(px((size * 0.34).max(9.5)))
                .font_weight(FontWeight::BOLD)
                .text_color(colors::ACCENT_TEXT),
        )
}

/// Monospaced text: commands, paths, versions, ports, log lines.
pub fn mono(content: impl IntoReactive<SharedString>) -> Text {
    text(content)
        .text_size(px(12.5))
        .font_family(move || {
            theme()
                .font_mono
                .clone()
                .unwrap_or_else(|| MONO_FALLBACK.into())
        })
        .text_color(colors::TEXT_MUTED)
}

/// A sunken area for long text: the log, a command's output.
pub fn well() -> View {
    view()
        .py(px(10.0))
        .px(px(12.0))
        .rounded(px(CONTROL_RADIUS))
        .bg(colors::WELL)
        .border_1()
        .border_color(colors::BORDER)
}

/// A row of the sidebar: 34 high, its content muted until selected.
pub fn sidebar_row(selected: impl Fn() -> bool + Copy + 'static) -> ButtonElement {
    button()
        .h(px(size::ROW_HEIGHT))
        .px(px(size::ROW_PAD_X))
        .flex_row()
        .items_center()
        .gap(px(size::ROW_GAP))
        .rounded(px(size::ROW_RADIUS))
        .transition()
        .selected(selected)
        .hover(|s| s.bg(colors::SURFACE_HOVER))
        .selected_style(|s| s.bg(colors::SELECTED))
        .focus_visible(|s| s.outline(px(2.0)).outline_color(colors::RING))
}

/// A row's name: muted, the text color while selected.
pub fn row_label(
    label: impl IntoReactive<SharedString>,
    selected: impl Fn() -> bool + Copy + 'static,
) -> Text {
    text(label)
        .flex_1()
        .min_w(px(0.0))
        .number_of_lines(1)
        .text_size(px(size::ROW_TEXT))
        .text_color(move || {
            if selected() {
                colors::TEXT
            } else {
                colors::TEXT_MUTED
            }
        })
}

/// A row's version, in mono at its end.
pub fn row_meta(content: impl IntoReactive<SharedString>) -> Text {
    mono(content)
        .flex_shrink_0()
        .number_of_lines(1)
        .text_size(px(size::META_TEXT))
        .text_color(colors::TEXT_FAINT)
}

/// A group's label in the sidebar ("Stack", "Sites"), `extra` at its end.
pub fn group_label(label: &'static str, extra: impl IntoElement) -> View {
    let (top, x, bottom) = size::GROUP_PAD;
    view()
        .flex_row()
        .items_center()
        .justify_between()
        .h(px(top + bottom + 20.0))
        .pt(px(top))
        .pb(px(bottom))
        .px(px(x))
        .child(
            text(label)
                .text_size(px(size::GROUP_TEXT))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(colors::TEXT_FAINT),
        )
        .child(extra)
}
