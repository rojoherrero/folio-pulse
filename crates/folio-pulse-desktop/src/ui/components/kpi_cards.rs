use folio_pulse_core::domain::money::{format_eur, format_signed_eur, format_signed_pct};
use folio_pulse_core::domain::portfolio::PortfolioSummary;
use crate::ui::theme;
use egui::{Align, Color32, Layout, RichText, Ui};

pub fn render_kpi_cards(ui: &mut Ui, summary: &PortfolioSummary) {
    let available_width = ui.available_width();
    let gap = 12.0_f32;
    let cols = if available_width >= 760.0 { 4 } else { 2 };
    let card_width = ((available_width - gap * (cols - 1) as f32) / cols as f32).max(160.0);
    let card_height = 104.0_f32;

    let pnl_color = theme::delta_color(summary.total_pnl_eur);
    let daily_color = theme::delta_color(summary.daily_change_eur);

    let cards = [
        (
            "NET WORTH",
            format_eur(summary.total_value_eur),
            format!("{} active holdings", summary.holdings.len()),
            theme::TEXT_PRIMARY,
            theme::TEXT_SECONDARY,
        ),
        (
            "TOTAL INVESTED",
            format_eur(summary.total_invested_eur),
            "Net EUR cost basis".to_string(),
            theme::TEXT_PRIMARY,
            theme::TEXT_SECONDARY,
        ),
        (
            "TOTAL P&L",
            format_signed_eur(summary.total_pnl_eur),
            format!("{} all-time return", format_signed_pct(summary.total_pnl_pct)),
            pnl_color,
            pnl_color,
        ),
        (
            "DAILY CHANGE",
            format_signed_eur(summary.daily_change_eur),
            format!(
                "{} vs prior close",
                format_signed_pct(summary.daily_change_pct)
            ),
            daily_color,
            daily_color,
        ),
    ];

    for (row_idx, chunk) in cards.chunks(cols).enumerate() {
        if row_idx > 0 {
            ui.add_space(10.0);
        }
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (label, value, subtitle, val_color, sub_color) in chunk {
                ui.allocate_ui_with_layout(
                    egui::vec2(card_width, card_height),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.set_min_width(card_width);
                        ui.set_max_width(card_width);
                        kpi_card(ui, card_width, label, value, subtitle, *val_color, *sub_color);
                    },
                );
            }
        });
    }
}

fn kpi_card(
    ui: &mut Ui,
    width: f32,
    label: &str,
    value: &str,
    subtitle: &str,
    value_color: Color32,
    subtitle_color: Color32,
) {
    let inner_w = (width - 34.0).max(120.0);
    theme::card_frame().show(ui, |ui| {
        ui.set_min_width(inner_w);
        ui.set_max_width(inner_w);
        ui.vertical(|ui| {
            ui.label(
                RichText::new(label)
                    .size(11.0)
                    .strong()
                    .color(theme::TEXT_MUTED),
            );
            ui.add_space(6.0);
            ui.label(RichText::new(value).size(24.0).strong().color(value_color));
            ui.add_space(4.0);
            ui.label(RichText::new(subtitle).size(12.5).color(subtitle_color));
        });
    });
}
