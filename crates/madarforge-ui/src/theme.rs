//! The workbench visual language: dark, industrial, high-contrast.
//!
//! The palette is deliberately narrow — cool greys for chrome, one saturated
//! accent for interaction, and *semantic* colours reserved for electrical state
//! (power, ground, signal, fault). Colour therefore means something: if a wire is
//! amber it is a signal, and that is never decorative.

use egui::{Color32, Stroke, Visuals};

/// Surface behind everything.
pub const BG_DEEP: Color32 = Color32::from_rgb(13, 15, 19);
/// Standard panel background.
pub const BG_PANEL: Color32 = Color32::from_rgb(20, 23, 29);
/// Raised surface: tabs, cards, list rows.
pub const BG_RAISED: Color32 = Color32::from_rgb(28, 32, 40);
/// Dividers and inactive strokes.
pub const LINE: Color32 = Color32::from_rgb(46, 52, 63);
/// Primary text.
pub const TEXT: Color32 = Color32::from_rgb(214, 221, 232);
/// Secondary text, hints, units.
pub const TEXT_DIM: Color32 = Color32::from_rgb(138, 148, 165);
/// Interaction accent (industrial cyan).
pub const ACCENT: Color32 = Color32::from_rgb(74, 214, 214);
/// Accent, subdued.
pub const ACCENT_DIM: Color32 = Color32::from_rgb(38, 122, 122);
/// Positive/verified state.
pub const OK: Color32 = Color32::from_rgb(102, 200, 130);
/// Warning state.
pub const WARN: Color32 = Color32::from_rgb(230, 176, 92);
/// Error state.
pub const ERROR: Color32 = Color32::from_rgb(232, 108, 108);
/// Power nets (VCC).
pub const POWER: Color32 = Color32::from_rgb(226, 122, 92);
/// Ground nets.
pub const GROUND: Color32 = Color32::from_rgb(122, 152, 196);
/// Signal wires.
pub const SIGNAL: Color32 = Color32::from_rgb(196, 206, 122);

/// Build the egui visuals for the workbench.
pub fn visuals() -> Visuals {
    let mut visuals = Visuals::dark();
    visuals.panel_fill = BG_PANEL;
    visuals.window_fill = BG_RAISED;
    visuals.extreme_bg_color = BG_DEEP;
    visuals.faint_bg_color = BG_RAISED;
    visuals.override_text_color = Some(TEXT);
    visuals.window_stroke = Stroke::new(1.0_f32, LINE);
    visuals.selection.bg_fill = ACCENT_DIM;
    visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.hyperlink_color = ACCENT;
    visuals.widgets.noninteractive.bg_fill = BG_PANEL;
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_DIM);
    visuals.widgets.inactive.bg_fill = BG_RAISED;
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(38, 46, 58);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.widgets.active.bg_fill = ACCENT_DIM;
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, ACCENT);
    visuals
}

/// Parse the component library's `#rrggbb` accent hint.
///
/// The library stores colours as CSS-style hex; anything unparseable falls back
/// to the neutral text colour rather than inventing a meaning.
pub fn accent(hex: &str) -> Color32 {
    let hex = hex.trim_start_matches('#');
    if hex.len() != 6 {
        return TEXT;
    }
    let channel = |range: std::ops::Range<usize>| u8::from_str_radix(&hex[range], 16).ok();
    match (
        channel(0..2),
        channel(2..4),
        channel(4..6),
    ) {
        (Some(r), Some(g), Some(b)) => Color32::from_rgb(r, g, b),
        _ => TEXT,
    }
}

/// Colour for a diagnostics severity.
pub fn severity(is_error: bool) -> Color32 {
    if is_error {
        ERROR
    } else {
        WARN
    }
}
