use egui::{Color32, CornerRadius, Frame, Margin, Stroke, Style, Visuals};

pub const BG_CANVAS: Color32 = Color32::from_rgb(13, 17, 23);
pub const BG_PANEL: Color32 = Color32::from_rgb(18, 24, 33);
pub const BG_CARD: Color32 = Color32::from_rgb(22, 29, 40);
pub const BG_ELEVATED: Color32 = Color32::from_rgb(30, 39, 54);
pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(44, 55, 72);

pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(235, 240, 247);
pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(148, 163, 184);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(100, 116, 139);

pub const ACCENT_BLUE: Color32 = Color32::from_rgb(59, 130, 246);
pub const ACCENT_CYAN: Color32 = Color32::from_rgb(34, 211, 238);
pub const POSITIVE_GREEN: Color32 = Color32::from_rgb(34, 197, 94);
pub const NEGATIVE_RED: Color32 = Color32::from_rgb(239, 68, 68);
pub const WARNING_AMBER: Color32 = Color32::from_rgb(245, 158, 11);

pub const CHART_PALETTE: [Color32; 8] = [
    Color32::from_rgb(59, 130, 246),  // Blue
    Color32::from_rgb(16, 185, 129),  // Emerald
    Color32::from_rgb(245, 158, 11),  // Amber / Gold
    Color32::from_rgb(139, 92, 246),  // Violet
    Color32::from_rgb(6, 182, 212),   // Cyan
    Color32::from_rgb(236, 72, 153),  // Pink
    Color32::from_rgb(249, 115, 22),  // Orange
    Color32::from_rgb(132, 204, 22),  // Lime
];

pub fn apply_theme(ctx: &egui::Context) {
    let mut visuals = Visuals::dark();
    visuals.panel_fill = BG_CANVAS;
    visuals.window_fill = BG_PANEL;
    visuals.extreme_bg_color = Color32::from_rgb(11, 15, 20);
    visuals.faint_bg_color = BG_CARD;
    visuals.widgets.noninteractive.bg_fill = BG_CARD;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);

    visuals.widgets.inactive.bg_fill = BG_ELEVATED;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(6);

    visuals.widgets.hovered.bg_fill = Color32::from_rgb(41, 53, 72);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT_BLUE);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(6);

    visuals.widgets.active.bg_fill = ACCENT_BLUE;
    visuals.widgets.active.corner_radius = CornerRadius::same(6);

    visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(59, 130, 246, 65);
    visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT_BLUE);
    visuals.window_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.window_corner_radius = CornerRadius::same(10);

    ctx.set_visuals(visuals);

    let mut style: Style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(10.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    style.spacing.scroll = egui::style::ScrollStyle::solid();
    ctx.set_style(style);
}

pub fn card_frame() -> Frame {
    Frame::new()
        .fill(BG_CARD)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(16))
}

pub fn delta_color(val: f64) -> Color32 {
    if val > 0.004 {
        POSITIVE_GREEN
    } else if val < -0.004 {
        NEGATIVE_RED
    } else {
        TEXT_SECONDARY
    }
}
