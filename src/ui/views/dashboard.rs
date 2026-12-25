use crate::domain::asset::Asset;
use crate::domain::portfolio::PortfolioSummary;
use crate::ui::components::donut_chart::{AllocationTab, render_allocation_card};
use crate::ui::components::holdings_table::{HoldingsAction, render_holdings_table};
use crate::ui::components::kpi_cards::render_kpi_cards;
use crate::ui::components::performance_chart::{ChartRange, render_performance_chart};
use crate::ui::theme;
use egui::{Align, Layout, RichText, Ui};

pub enum DashboardAction {
    None,
    OpenAddPurchase,
    OpenAddPurchaseForAsset(Asset),
    ImportCsv,
    OpenSettings,
}

pub fn render_dashboard(
    ui: &mut Ui,
    summary: &PortfolioSummary,
    chart_range: &mut ChartRange,
    allocation_tab: &mut AllocationTab,
    has_eulerpool_key: bool,
) -> DashboardAction {
    let mut action = DashboardAction::None;

    if summary.holdings.is_empty() {
        ui.add_space(28.0);
        ui.vertical_centered(|ui| {
            theme::card_frame().show(ui, |ui| {
                ui.set_max_width(560.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new("Welcome to Folio Pulse")
                            .size(22.0)
                            .strong()
                            .color(theme::TEXT_PRIMARY),
                    );
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(
                            "Track European UCITS ETFs, ETCs, and Crypto in EUR (€).\nEnter the date and EUR amount of each purchase — Folio Pulse fetches the market prices and caches everything locally in SQLite.",
                        )
                        .size(13.5)
                        .color(theme::TEXT_SECONDARY),
                    );
                    ui.add_space(18.0);
                    ui.horizontal(|ui| {
                        ui.add_space(40.0);
                        if ui
                            .button(RichText::new("+ Add First Purchase").strong().size(14.0))
                            .clicked()
                        {
                            action = DashboardAction::OpenAddPurchase;
                        }
                        if ui
                            .button(RichText::new("Import CSV…").size(14.0))
                            .clicked()
                        {
                            action = DashboardAction::ImportCsv;
                        }
                        if !has_eulerpool_key
                            && ui
                                .button(RichText::new("Eulerpool API Key").size(14.0))
                                .clicked()
                        {
                            action = DashboardAction::OpenSettings;
                        }
                    });
                    ui.add_space(10.0);
                    ui.label(
                        RichText::new(
                            "Tip: You can also drag & drop a .csv file onto this window. CoinGecko works keyless; add your Eulerpool key in Settings for European ETFs/ETCs.",
                        )
                        .size(11.5)
                        .color(theme::TEXT_MUTED),
                    );
                });
            });
        });
        return action;
    }

    render_kpi_cards(ui, summary);
    ui.add_space(14.0);

    // Middle row: Performance Chart (65%) + Allocation Donut (35%), each strictly top-down.
    let total_w = ui.available_width();
    let gap = 14.0_f32;
    let row_height = 370.0_f32;

    if total_w >= 760.0 {
        let right_w = ((total_w - gap) * 0.35).clamp(290.0, 420.0);
        let left_w = (total_w - gap - right_w).max(360.0);

        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;

            ui.allocate_ui_with_layout(
                egui::vec2(left_w, row_height),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.set_min_width(left_w);
                    ui.set_max_width(left_w);
                    render_performance_chart(ui, chart_range, &summary.history, left_w, row_height);
                },
            );

            ui.allocate_ui_with_layout(
                egui::vec2(right_w, row_height),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.set_min_width(right_w);
                    ui.set_max_width(right_w);
                    let slices = match *allocation_tab {
                        AllocationTab::Asset => &summary.allocation_by_asset,
                        AllocationTab::AssetType => &summary.allocation_by_type,
                        AllocationTab::Category => &summary.allocation_by_category,
                    };
                    render_allocation_card(
                        ui,
                        allocation_tab,
                        slices,
                        summary.total_value_eur,
                        right_w,
                        row_height,
                    );
                },
            );
        });
    } else {
        // Stack vertically on narrow windows so neither chart gets cramped.
        render_performance_chart(ui, chart_range, &summary.history, total_w, 320.0);
        ui.add_space(12.0);
        let slices = match *allocation_tab {
            AllocationTab::Asset => &summary.allocation_by_asset,
            AllocationTab::AssetType => &summary.allocation_by_type,
            AllocationTab::Category => &summary.allocation_by_category,
        };
        render_allocation_card(
            ui,
            allocation_tab,
            slices,
            summary.total_value_eur,
            total_w,
            340.0,
        );
    }

    ui.add_space(14.0);
    match render_holdings_table(ui, &summary.holdings) {
        HoldingsAction::None => {}
        HoldingsAction::QuickAddPurchase(asset) => {
            action = DashboardAction::OpenAddPurchaseForAsset(asset);
        }
    }

    action
}
