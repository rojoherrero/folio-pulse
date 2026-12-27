use folio_pulse_core::domain::asset::Asset;
use folio_pulse_core::domain::dca::{BuyChartMarker, DcaPlan, DcaScheduleItem};
use folio_pulse_core::domain::portfolio::PortfolioSummary;
use crate::ui::components::dca_banner::{DcaBannerAction, render_dca_banner};
use crate::ui::components::donut_chart::{AllocationTab, render_allocation_card};
use crate::ui::components::holdings_table::{HoldingsAction, render_holdings_table};
use crate::ui::components::kpi_cards::render_kpi_cards;
use crate::ui::components::performance_chart::{ChartRange, render_performance_chart};
use crate::ui::theme;
use chrono::NaiveDate;
use egui::{Align, Layout, RichText, Ui};

pub enum DashboardAction {
    None,
    OpenAddPurchase,
    OpenAddPurchaseForAsset(Asset),
    OpenPrefilledDcaBuy {
        asset: Asset,
        scheduled_date: NaiveDate,
        default_amount: Option<f64>,
    },
    OneClickLogDca {
        asset_id: String,
        scheduled_date: NaiveDate,
        amount_eur: f64,
    },
    ConfigureDca {
        asset: Asset,
        existing_plan: Option<DcaPlan>,
    },
    ImportCsv,
    OpenSettings,
}

#[allow(clippy::too_many_arguments)]
pub fn render_dashboard(
    ui: &mut Ui,
    summary: &PortfolioSummary,
    dca_plans: &[DcaPlan],
    dca_schedule: &[DcaScheduleItem],
    buy_markers: &[BuyChartMarker],
    chart_range: &mut ChartRange,
    show_buy_markers: &mut bool,
    allocation_tab: &mut AllocationTab,
    has_eulerpool_key: bool,
    is_busy: bool,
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
                            "Track European UCITS ETFs, ETCs, and Bitcoin in EUR (€).\nEnter the date and EUR amount of each purchase — Folio Pulse fetches the market prices and caches everything locally in SQLite.",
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

    if !dca_schedule.is_empty() {
        ui.add_space(12.0);
        match render_dca_banner(ui, dca_schedule, is_busy) {
            DcaBannerAction::None => {}
            DcaBannerAction::OneClickLog {
                asset_id,
                scheduled_date,
                amount_eur,
            } => {
                action = DashboardAction::OneClickLogDca {
                    asset_id,
                    scheduled_date,
                    amount_eur,
                };
            }
            DcaBannerAction::OpenPrefilledBuy {
                asset,
                scheduled_date,
                default_amount,
            } => {
                action = DashboardAction::OpenPrefilledDcaBuy {
                    asset,
                    scheduled_date,
                    default_amount,
                };
            }
            DcaBannerAction::EditPlan { asset, plan } => {
                action = DashboardAction::ConfigureDca {
                    asset,
                    existing_plan: Some(plan),
                };
            }
        }
    }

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
                    render_performance_chart(
                        ui,
                        chart_range,
                        show_buy_markers,
                        &summary.history,
                        buy_markers,
                        left_w,
                        row_height,
                    );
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
        render_performance_chart(
            ui,
            chart_range,
            show_buy_markers,
            &summary.history,
            buy_markers,
            total_w,
            320.0,
        );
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
    match render_holdings_table(ui, &summary.holdings, dca_plans) {
        HoldingsAction::None => {}
        HoldingsAction::QuickAddPurchase(asset) => {
            action = DashboardAction::OpenAddPurchaseForAsset(asset);
        }
        HoldingsAction::ConfigureDca(asset) => {
            let existing_plan = dca_plans.iter().find(|p| p.asset_id == asset.id).cloned();
            action = DashboardAction::ConfigureDca {
                asset,
                existing_plan,
            };
        }
    }

    action
}
