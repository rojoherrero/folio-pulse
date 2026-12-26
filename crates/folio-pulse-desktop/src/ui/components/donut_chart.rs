use folio_pulse_core::domain::money::format_eur;
use folio_pulse_core::domain::portfolio::AllocationSlice;
use crate::ui::theme;
use egui::{Align2, Color32, FontId, Pos2, RichText, Sense, Shape, Stroke, Ui, Vec2};
use std::f32::consts::{FRAC_PI_2, TAU};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AllocationTab {
    Asset,
    AssetType,
    Category,
}

impl AllocationTab {
    pub const ALL: [AllocationTab; 3] = [
        AllocationTab::Asset,
        AllocationTab::AssetType,
        AllocationTab::Category,
    ];

    pub fn label(self) -> &'static str {
        match self {
            AllocationTab::Asset => "Asset",
            AllocationTab::AssetType => "Type",
            AllocationTab::Category => "Category",
        }
    }
}

pub fn render_allocation_card(
    ui: &mut Ui,
    active_tab: &mut AllocationTab,
    slices: &[AllocationSlice],
    total_value_eur: f64,
    card_width: f32,
    card_height: f32,
) {
    let inner_w = (card_width - 34.0).max(200.0);
    let inner_h = (card_height - 34.0).max(200.0);

    theme::card_frame().show(ui, |ui| {
        ui.set_min_width(inner_w);
        ui.set_max_width(inner_w);
        ui.set_min_height(inner_h);

        ui.vertical(|ui| {
            ui.set_width(inner_w);

            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Allocation")
                        .size(15.0)
                        .strong()
                        .color(theme::TEXT_PRIMARY),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    for tab in AllocationTab::ALL.iter().rev() {
                        let selected = *active_tab == *tab;
                        if ui.selectable_label(selected, tab.label()).clicked() {
                            *active_tab = *tab;
                        }
                    }
                });
            });

            ui.add_space(10.0);

            if slices.is_empty() || total_value_eur <= 1e-9 {
                ui.allocate_ui(Vec2::new(inner_w, inner_h - 40.0), |ui| {
                    ui.centered_and_justified(|ui| {
                        ui.label(
                            RichText::new("No holdings yet")
                                .color(theme::TEXT_MUTED)
                                .size(13.0),
                        );
                    });
                });
                return;
            }

            let chart_size = 178.0_f32;
            ui.vertical_centered(|ui| {
                let (rect, response) =
                    ui.allocate_exact_size(Vec2::splat(chart_size), Sense::hover());
                let painter = ui.painter_at(rect);
                let center = rect.center();
                let outer_r = chart_size * 0.45;
                let inner_r = outer_r * 0.62;

                let hovered_idx = response
                    .hover_pos()
                    .and_then(|pos| hit_test_slice(pos, center, inner_r, outer_r, slices));

                let mut start_angle = -FRAC_PI_2;
                for (i, slice) in slices.iter().enumerate() {
                    let frac = (slice.weight_pct / 100.0).clamp(0.0, 1.0) as f32;
                    let sweep = frac * TAU;
                    if sweep < 0.002 {
                        continue;
                    }
                    let color = theme::CHART_PALETTE[i % theme::CHART_PALETTE.len()];
                    let r_out = if hovered_idx == Some(i) {
                        outer_r + 4.0
                    } else {
                        outer_r
                    };
                    paint_donut_arc(&painter, center, inner_r, r_out, start_angle, sweep, color);
                    start_angle += sweep;
                }

                // Center readout shows hovered slice or total portfolio value.
                if let Some(idx) = hovered_idx {
                    let s = &slices[idx];
                    painter.text(
                        center - Vec2::new(0.0, 14.0),
                        Align2::CENTER_CENTER,
                        truncate_label(&s.label, 14),
                        FontId::proportional(11.5),
                        theme::TEXT_SECONDARY,
                    );
                    painter.text(
                        center + Vec2::new(0.0, 3.0),
                        Align2::CENTER_CENTER,
                        format!("{:.1}%", s.weight_pct),
                        FontId::proportional(16.0),
                        theme::TEXT_PRIMARY,
                    );
                    painter.text(
                        center + Vec2::new(0.0, 20.0),
                        Align2::CENTER_CENTER,
                        format_eur(s.value_eur),
                        FontId::proportional(11.0),
                        theme::TEXT_MUTED,
                    );
                } else {
                    painter.text(
                        center - Vec2::new(0.0, 9.0),
                        Align2::CENTER_CENTER,
                        "Total EUR",
                        FontId::proportional(11.0),
                        theme::TEXT_MUTED,
                    );
                    painter.text(
                        center + Vec2::new(0.0, 9.0),
                        Align2::CENTER_CENTER,
                        format_eur(total_value_eur),
                        FontId::proportional(14.5),
                        theme::TEXT_PRIMARY,
                    );
                }
            });

            ui.add_space(6.0);
            ui.separator();
            ui.add_space(4.0);

            egui::ScrollArea::vertical()
                .id_salt("allocation_legend_scroll")
                .max_height((inner_h - chart_size - 56.0).max(80.0))
                .show(ui, |ui| {
                    for (i, slice) in slices.iter().enumerate() {
                        let color = theme::CHART_PALETTE[i % theme::CHART_PALETTE.len()];
                        ui.horizontal(|ui| {
                            let (dot_rect, _) =
                                ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                            ui.painter().circle_filled(dot_rect.center(), 4.5, color);
                            ui.label(
                                RichText::new(truncate_label(&slice.label, 20))
                                    .size(12.5)
                                    .color(theme::TEXT_PRIMARY),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        RichText::new(format!("{:.1}%", slice.weight_pct))
                                            .size(12.5)
                                            .strong()
                                            .color(theme::TEXT_PRIMARY),
                                    );
                                    ui.label(
                                        RichText::new(format_eur(slice.value_eur))
                                            .size(12.0)
                                            .color(theme::TEXT_MUTED),
                                    );
                                },
                            );
                        });
                    }
                });
        });
    });
}

fn hit_test_slice(
    pos: Pos2,
    center: Pos2,
    inner_r: f32,
    outer_r: f32,
    slices: &[AllocationSlice],
) -> Option<usize> {
    let delta = pos - center;
    let dist = delta.length();
    if dist < inner_r || dist > outer_r + 6.0 {
        return None;
    }
    let mut angle = delta.y.atan2(delta.x) + FRAC_PI_2;
    if angle < 0.0 {
        angle += TAU;
    }
    let mut cursor = 0.0_f32;
    for (i, slice) in slices.iter().enumerate() {
        let sweep = ((slice.weight_pct / 100.0).clamp(0.0, 1.0) as f32) * TAU;
        if angle >= cursor && angle <= cursor + sweep {
            return Some(i);
        }
        cursor += sweep;
    }
    None
}

fn paint_donut_arc(
    painter: &egui::Painter,
    center: Pos2,
    inner_r: f32,
    outer_r: f32,
    start_angle: f32,
    sweep: f32,
    color: Color32,
) {
    let steps = ((sweep / 0.08).ceil() as usize).clamp(4, 96);
    let mut mesh = egui::Mesh::default();
    let gap_angle = if sweep < TAU - 0.02 { 0.012 } else { 0.0 };
    let eff_start = start_angle + gap_angle * 0.5;
    let eff_sweep = (sweep - gap_angle).max(0.002);

    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let a = eff_start + eff_sweep * t;
        let (sin, cos) = a.sin_cos();
        let p_in = Pos2::new(center.x + cos * inner_r, center.y + sin * inner_r);
        let p_out = Pos2::new(center.x + cos * outer_r, center.y + sin * outer_r);
        mesh.colored_vertex(p_in, color);
        mesh.colored_vertex(p_out, color);
        if i < steps {
            let base = (i * 2) as u32;
            mesh.add_triangle(base, base + 1, base + 2);
            mesh.add_triangle(base + 1, base + 3, base + 2);
        }
    }
    painter.add(Shape::mesh(mesh));
    painter.circle_stroke(center, inner_r, Stroke::new(1.0_f32, theme::BG_CARD));
}

fn truncate_label(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let cut: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{cut}…")
    }
}
