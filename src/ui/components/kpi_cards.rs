use crate::domain::money::{format_eur, format_signed_eur, format_signed_pct};
use crate::domain::portfolio::PortfolioSummary;
use crate::ui::theme;
use egui::{Color32, RichText, Ui};

pub fn render_kpi_cards(ui: &mut Ui, summary: &PortfolioSummary) {
    let available_width = ui.available_width();
    let gap = 12.0;
    let card_width = ((available_width - gap * 3.0) / 4.0).max(180.0);

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = gap;

        kpi_card(
            ui,
            card_width,
            "NET WORTH",
            &format_eur(summary.total_value_eur),
            &format!("{} active holdings", summary.holdings.len()),
            theme::TEXT_PRIMARY,
            theme::TEXT_SECONDARY,
        );

        kpi_card(
            ui,
            card_width,
            "TOTAL INVESTED",
            &format_eur(summary.total_invested_eur),
            "Net EUR cost basis",
            theme::TEXT_PRIMARY,
            theme::TEXT_SECONDARY,
        );

        let pnl_color = theme::delta_color(summary.total_pnl_eur);
        kpi_card(
            ui,
            card_width,
            "TOTAL P&L",
            &format_signed_eur(summary.total_pnl_eur),
            &format!("{} all-time return", format_signed_pct(summary.total_pnl_pct)),
            pnl_color,
            pnl_color,
        );

        let daily_color = theme::delta_color(summary.daily_change_eur);
        kpi_card(
            ui,
            card_width,
            "DAILY CHANGE",
            &format_signed_eur(summary.daily_change_eur),
            &format!("{} vs prior close", format_signed_pct(summary.daily_change_pct)),
            daily_color,
            daily_color,
        );
    });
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
    theme::card_frame().show(ui, |ui| {
        ui.set_min_width((width - 32.0).max(120.0));
        ui.set_max_width((width - 32.0).max(120.0));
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
