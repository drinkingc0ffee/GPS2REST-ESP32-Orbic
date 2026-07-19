use eframe::egui::{self, Color32, FontId, Stroke, TextStyle, Visuals};

/// Light, high-contrast palette.
/// Success = green, failure = red (plus shape + text labels so color is not the only cue).

pub const BG: Color32 = Color32::from_rgb(242, 244, 247);
pub const PANEL: Color32 = Color32::from_rgb(255, 255, 255);
pub const PANEL_ALT: Color32 = Color32::from_rgb(232, 242, 252);
/// Text field fill: pale blue makes editable controls unmistakable on white cards.
pub const INPUT_BG: Color32 = Color32::from_rgb(224, 240, 255);
pub const BORDER: Color32 = Color32::from_rgb(90, 102, 118);
pub const TEXT: Color32 = Color32::from_rgb(27, 36, 48);
/// Use the same near-black ink for secondary text; do not render explanatory
/// text in gray.
pub const MUTED: Color32 = TEXT;
pub const ACCENT: Color32 = Color32::from_rgb(0, 90, 156);
/// Soft selected-state fill (opaque light blue; ~equivalent to accent @ low alpha on white).
pub const ACCENT_SOFT: Color32 = Color32::from_rgb(214, 230, 244);
pub const ON_ACCENT: Color32 = Color32::from_rgb(255, 255, 255);
/// Success / connected - green.
pub const GOOD: Color32 = Color32::from_rgb(22, 128, 62);
/// Attention - dark orange.
pub const WARN: Color32 = Color32::from_rgb(179, 107, 0);
/// Failure - red.
pub const BAD: Color32 = Color32::from_rgb(180, 35, 24);
pub const BANNER_INFO_BG: Color32 = Color32::from_rgb(224, 232, 242);
pub const BANNER_OK_BG: Color32 = Color32::from_rgb(220, 245, 227);
pub const BANNER_WARN_BG: Color32 = Color32::from_rgb(255, 236, 204);
pub const BANNER_ERR_BG: Color32 = Color32::from_rgb(255, 228, 224);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StatusKind {
    Neutral,
    Ok,
    Warn,
    Err,
}

impl StatusKind {
    pub fn color(self) -> Color32 {
        match self {
            Self::Neutral => MUTED,
            Self::Ok => GOOD,
            Self::Warn => WARN,
            Self::Err => BAD,
        }
    }

    pub fn fill(self) -> Color32 {
        match self {
            Self::Neutral => PANEL,
            Self::Ok => BANNER_OK_BG,
            Self::Warn => BANNER_WARN_BG,
            Self::Err => BANNER_ERR_BG,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Neutral => "Idle",
            Self::Ok => "Success",
            Self::Warn => "Attention",
            Self::Err => "Failed",
        }
    }
}

pub fn apply(ctx: &egui::Context) {
    let mut visuals = Visuals::light();
    visuals.override_text_color = Some(TEXT);
    visuals.widgets.noninteractive.bg_fill = PANEL;
    visuals.widgets.inactive.bg_fill = PANEL_ALT;
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(214, 222, 232);
    visuals.widgets.active.bg_fill = Color32::from_rgb(196, 210, 226);
    visuals.widgets.open.bg_fill = PANEL_ALT;
    visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(0, 90, 156, 48);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, MUTED);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, TEXT);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, TEXT);
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.5, BORDER);
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.5, BORDER);
    visuals.widgets.hovered.bg_stroke = Stroke::new(2.0, ACCENT);
    visuals.widgets.active.bg_stroke = Stroke::new(2.0, ACCENT);
    visuals.selection.stroke = Stroke::new(2.0, ACCENT);
    visuals.window_fill = BG;
    visuals.panel_fill = BG;
    // Used by TextEdit / DragValue frames - must not match PANEL white.
    visuals.extreme_bg_color = INPUT_BG;
    visuals.hyperlink_color = ACCENT;
    visuals.warn_fg_color = WARN;
    visuals.error_fg_color = BAD;
    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(10.0, 10.0);
    style.spacing.button_padding = egui::vec2(14.0, 8.0);
    style.spacing.indent = 18.0;
    style.spacing.text_edit_width = 420.0;
    // Slightly larger type for readability / low vision.
    style.text_styles.insert(TextStyle::Heading, FontId::proportional(28.0));
    style.text_styles.insert(TextStyle::Body, FontId::proportional(16.0));
    style.text_styles.insert(TextStyle::Button, FontId::proportional(16.0));
    style.text_styles.insert(TextStyle::Small, FontId::proportional(14.0));
    style.text_styles.insert(TextStyle::Monospace, FontId::monospace(14.0));
    ctx.set_style(style);
}
