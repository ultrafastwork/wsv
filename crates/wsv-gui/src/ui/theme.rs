//! wsv's look: "ink". Near-black neutral surfaces told apart by a slightly
//! lighter fill and a 1px hairline, with a single violet accent. The
//! purple → pink gradient is kept for the brand mark alone.
//!
//! The app always shows dark ([`APPEARANCE`]), so each color here is one
//! value for both appearances. [`tokens`] gives NSH's shadcn tokens (what
//! `nsh_base::theme()` reads) the same palette.

use nsh_core::element::{AdaptiveColor, Rgba, Tokens, rgb};
use nsh_core::platform::Appearance;

/// The app is dark whatever the system's appearance, and the window's own
/// controls (title bar buttons, scroll bars, menus) follow it.
pub const APPEARANCE: Appearance = Appearance::Dark;

const fn same(c: Rgba) -> AdaptiveColor {
    AdaptiveColor {
        light: c.to_hsla(),
        dark: c.to_hsla(),
    }
}

// Surfaces, darkest first.
/// Wells: the log view, a command's output.
pub const WELL: AdaptiveColor = same(rgb(0x050505));
/// The window behind everything.
pub const BG: AdaptiveColor = same(rgb(0x070707));
/// Text fields and segmented trays.
pub const FIELD: AdaptiveColor = same(rgb(0x0a0a0a));
/// The sidebar.
pub const SIDEBAR: AdaptiveColor = same(rgb(0x0b0b0b));
/// Cards.
pub const SURFACE: AdaptiveColor = same(rgb(0x0d0d0d));
/// Buttons.
pub const CONTROL: AdaptiveColor = same(rgb(0x111111));
/// Hovered cards and rows.
pub const SURFACE_HOVER: AdaptiveColor = same(rgb(0x121212));
/// The active version's row, a service's tile.
pub const RAISED: AdaptiveColor = same(rgb(0x141414));
/// The open page in the sidebar, the chosen tab.
pub const SELECTED: AdaptiveColor = same(rgb(0x171717));
/// Hovered buttons.
pub const CONTROL_HOVER: AdaptiveColor = same(rgb(0x1a1a1a));

// Hairlines.
/// Around cards, beside the sidebar.
pub const BORDER: AdaptiveColor = same(rgb(0x1b1b1b));
/// Around controls: buttons, fields, check boxes.
pub const BORDER_STRONG: AdaptiveColor = same(rgb(0x242424));
/// Around hovered controls.
pub const BORDER_HOVER: AdaptiveColor = same(rgb(0x333333));

// The accent: one violet. Fills stay deep so white text reads on them.
/// The main action's fill, ticked check boxes.
pub const ACCENT: AdaptiveColor = same(rgb(0x5b21b6));
/// The main action under the pointer.
pub const ACCENT_HOVER: AdaptiveColor = same(rgb(0x6d28d9));
/// The main action's hairline, progress bars, a focused field's hairline.
pub const ACCENT_LINE: AdaptiveColor = same(rgb(0x7c3aed));
/// Accent as text and icons: tile letters, the open page's icon, kinds.
pub const ACCENT_TEXT: AdaptiveColor = same(rgb(0xc4b5fd));

/// Text on the accent.
pub const ON_ACCENT: AdaptiveColor = same(rgb(0xffffff));
/// Headings and primary text.
pub const TEXT: AdaptiveColor = same(rgb(0xe8e8e8));
/// Secondary text.
pub const TEXT_MUTED: AdaptiveColor = same(rgb(0x9a9a9a));
/// Captions, section labels (4.5:1 on the darkest surfaces).
pub const TEXT_FAINT: AdaptiveColor = same(rgb(0x7a7a7a));
/// Keyboard focus rings.
pub const RING: AdaptiveColor = same(rgb(0xa78bfa));

// The states of a service.
/// Running, success.
pub const OK: AdaptiveColor = same(rgb(0x3ecf8e));
/// Degraded, warnings.
pub const WARN: AdaptiveColor = same(rgb(0xfbbf24));
/// Errors.
pub const BAD: AdaptiveColor = same(rgb(0xfb7185));
/// Stopped: quiet, not alarming.
pub const IDLE: AdaptiveColor = same(rgb(0x8a8a8a));

/// The tray icon's dot, as straight RGBA: it is drawn into pixels, not
/// styled, so it has one color for both appearances.
pub const TRAY_OK: [u8; 3] = [0x3e, 0xcf, 0x8e];
pub const TRAY_SOME: [u8; 3] = [0xfb, 0xbf, 0x24];
pub const TRAY_NONE: [u8; 3] = [0x9c, 0xa3, 0xaf];

/// NSH's shadcn tokens in this palette (what `nsh_base::theme()` and the
/// built-in controls read), as a theme file.
const THEME_JSON: &str = r##"{ "cssVars": {
  "theme": {
    "radius": "8px",
    "font-mono": "Cascadia Mono, Consolas, monospace"
  },
  "light": {
    "background": "#070707",
    "foreground": "#e8e8e8",
    "card": "#0d0d0d",
    "card-foreground": "#e8e8e8",
    "popover": "#111111",
    "popover-foreground": "#e8e8e8",
    "primary": "#5b21b6",
    "primary-foreground": "#ffffff",
    "secondary": "#111111",
    "secondary-foreground": "#e8e8e8",
    "muted": "#111111",
    "muted-foreground": "#9a9a9a",
    "accent": "#1a1a1a",
    "accent-foreground": "#ffffff",
    "destructive": "#fb7185",
    "border": "#1b1b1b",
    "input": "#242424",
    "ring": "#a78bfa",
    "chart-1": "#7c3aed",
    "chart-2": "#c4b5fd",
    "chart-3": "#ec4899",
    "chart-4": "#9a9a9a",
    "chart-5": "#3ecf8e",
    "sidebar": "#0b0b0b",
    "sidebar-foreground": "#e8e8e8",
    "sidebar-primary": "#5b21b6",
    "sidebar-primary-foreground": "#ffffff",
    "sidebar-accent": "#171717",
    "sidebar-accent-foreground": "#ffffff",
    "sidebar-border": "#1b1b1b",
    "sidebar-ring": "#a78bfa"
  }
} }"##;

/// The app's design tokens: [`THEME_JSON`] over NSH's defaults.
pub fn tokens() -> Tokens {
    nsh_base::Theme::from_json(THEME_JSON)
        .expect("the theme is JSON")
        .into_tokens()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every value is read: a typo would silently fall back to shadcn's.
    #[test]
    fn the_theme_reads_whole() {
        let (theme, ignored) = nsh_base::Theme::from_json_lenient(THEME_JSON).unwrap();
        assert!(ignored.is_empty(), "{ignored:?}");
        assert_eq!(theme.radius.0, 8.0);
        // Surfaces are opaque: hairlines, not translucency, separate them.
        assert_eq!(theme.card.dark.a, 1.0);
    }
}
