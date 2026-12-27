use folio_pulse_core::domain::asset::Asset;
use folio_pulse_core::domain::dca::DcaPlan;
use folio_pulse_core::domain::money::{
    format_eur, format_quantity, format_signed_eur, format_signed_pct,
};
use folio_pulse_core::domain::portfolio::HoldingSnapshot;
use crate::ui::theme;
use egui::{Color32, CornerRadius, RichText, Ui, Vec2};
use egui_extras::{Column, TableBuilder};
use std::collections::HashMap;

pub enum HoldingsAction {
    None,
    QuickAddPurchase(Asset),
    ConfigureDca(Asset),
}

pub fn render_holdings_table(
    ui: &mut Ui,
    holdings: &[HoldingSnapshot],
    dca_plans: &[DcaPlan],
) -> HoldingsAction {
    let mut action = HoldingsAction::None;
    let plan_map: HashMap<&str, &DcaPlan> = dca_plans
        .iter()
        .map(|p| (p.asset_id.as_str(), p))
        .collect();

    theme::card_frame().show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Holdings")
                    .size(15.0)
                    .strong()
                    .color(theme::TEXT_PRIMARY),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new("All values in EUR (€)")
                        .size(12.0)
                        .color(theme::TEXT_MUTED),
                );
            });
        });

        ui.add_space(10.0);

        if holdings.is_empty() {
            ui.label(
                RichText::new("No active positions.")
                    .color(theme::TEXT_MUTED)
                    .size(13.0),
            );
            return;
        }

        let min_table_width = ui.available_width().max(1220.0);
        egui::ScrollArea::horizontal()
            .id_salt("holdings_horizontal_scroll")
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.set_min_width(min_table_width);
                let table = TableBuilder::new(ui)
                    .vscroll(false)
                    .striped(true)
                    .resizable(true)
                    .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                    .column(Column::remainder().at_least(200.0)) // Asset
                    .column(Column::initial(60.0).at_least(54.0)) // Type
                    .column(Column::initial(115.0).at_least(90.0)) // Category
                    .column(Column::initial(80.0).at_least(68.0)) // Qty
                    .column(Column::initial(88.0).at_least(76.0)) // Avg Cost
                    .column(Column::initial(92.0).at_least(78.0)) // Current
                    .column(Column::initial(102.0).at_least(86.0)) // Value
                    .column(Column::initial(126.0).at_least(105.0)) // P&L
                    .column(Column::initial(72.0).at_least(62.0)) // Daily
                    .column(Column::initial(84.0).at_least(72.0)) // Weight
                    .column(Column::initial(114.0).at_least(98.0)) // DCA Schedule
                    .column(Column::initial(68.0).at_least(64.0)); // Quick + Buy

                table
                    .header(26.0, |mut header| {
                for title in [
                    "Asset",
                    "Type",
                    "Category",
                    "Quantity",
                    "Avg Cost",
                    "Price",
                    "Value",
                    "Unrealized P&L",
                    "Daily",
                    "Weight",
                    "DCA",
                    "",
                ] {
                    header.col(|ui| {
                        ui.label(
                            RichText::new(title)
                                .size(11.5)
                                .strong()
                                .color(theme::TEXT_MUTED),
                        );
                    });
                }
            })
            .body(|mut body| {
                for h in holdings {
                    body.row(44.0, |mut row| {
                        row.col(|ui| {
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new(h.asset.display_code())
                                        .strong()
                                        .size(13.5)
                                        .color(theme::TEXT_PRIMARY),
                                );
                                let sub = match &h.asset.isin {
                                    Some(isin) => format!("{isin} · {}", h.asset.name),
                                    None => h.asset.name.clone(),
                                };
                                ui.label(
                                    RichText::new(truncate(&sub, 34))
                                        .size(11.0)
                                        .color(theme::TEXT_MUTED),
                                );
                            });
                        });

                        row.col(|ui| {
                            let badge_bg = match h.asset.asset_type {
                                folio_pulse_core::domain::asset::AssetType::Etf => {
                                    Color32::from_rgba_unmultiplied(59, 130, 246, 45)
                                }
                                folio_pulse_core::domain::asset::AssetType::Etc => {
                                    Color32::from_rgba_unmultiplied(245, 158, 11, 45)
                                }
                                folio_pulse_core::domain::asset::AssetType::Bitcoin => {
                                    Color32::from_rgba_unmultiplied(247, 147, 26, 55)
                                }
                            };
                            egui::Frame::new()
                                .fill(badge_bg)
                                .corner_radius(CornerRadius::same(4))
                                .inner_margin(egui::Margin::symmetric(6, 2))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(h.asset.asset_type.as_str())
                                            .size(11.0)
                                            .strong()
                                            .color(theme::TEXT_PRIMARY),
                                    );
                                });
                        });

                        row.col(|ui| {
                            ui.label(
                                RichText::new(&h.asset.category)
                                    .size(12.5)
                                    .color(theme::TEXT_SECONDARY),
                            );
                        });

                        row.col(|ui| {
                            ui.label(
                                RichText::new(format_quantity(h.quantity))
                                    .size(12.5)
                                    .color(theme::TEXT_PRIMARY),
                            );
                        });

                        row.col(|ui| {
                            ui.label(
                                RichText::new(format_eur(h.avg_cost_eur))
                                    .size(12.5)
                                    .color(theme::TEXT_SECONDARY),
                            );
                        });

                        row.col(|ui| {
                            let price_text = format_eur(h.current_price_eur);
                            let color = if h.has_live_quote {
                                theme::TEXT_PRIMARY
                            } else {
                                theme::TEXT_MUTED
                            };
                            ui.label(RichText::new(price_text).size(12.5).color(color));
                        });

                        row.col(|ui| {
                            ui.label(
                                RichText::new(format_eur(h.market_value_eur))
                                    .size(13.0)
                                    .strong()
                                    .color(theme::TEXT_PRIMARY),
                            );
                        });

                        row.col(|ui| {
                            let c = theme::delta_color(h.unrealized_pnl_eur);
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new(format_signed_eur(h.unrealized_pnl_eur))
                                        .size(12.5)
                                        .strong()
                                        .color(c),
                                );
                                ui.label(
                                    RichText::new(format_signed_pct(h.unrealized_pnl_pct))
                                        .size(11.0)
                                        .color(c),
                                );
                            });
                        });

                        row.col(|ui| {
                            let c = theme::delta_color(h.daily_change_pct);
                            ui.label(
                                RichText::new(format_signed_pct(h.daily_change_pct))
                                    .size(12.5)
                                    .color(c),
                            );
                        });

                        row.col(|ui| {
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new(format!("{:.1}%", h.weight_pct))
                                        .size(12.0)
                                        .color(theme::TEXT_PRIMARY),
                                );
                                let (bar_rect, _) = ui.allocate_exact_size(
                                    Vec2::new(66.0, 5.0),
                                    egui::Sense::hover(),
                                );
                                ui.painter().rect_filled(
                                    bar_rect,
                                    CornerRadius::same(2),
                                    theme::BG_ELEVATED,
                                );
                                let fill_w = (bar_rect.width() * (h.weight_pct as f32 / 100.0))
                                    .clamp(2.0, bar_rect.width());
                                let fill_rect = egui::Rect::from_min_size(
                                    bar_rect.min,
                                    Vec2::new(fill_w, bar_rect.height()),
                                );
                                ui.painter().rect_filled(
                                    fill_rect,
                                    CornerRadius::same(2),
                                    theme::ACCENT_BLUE,
                                );
                            });
                        });

                        row.col(|ui| {
                            match plan_map.get(h.asset.id.as_str()).copied() {
                                Some(plan) if plan.enabled => {
                                    if ui
                                        .small_button(
                                            RichText::new(plan.short_label())
                                                .size(11.0)
                                                .color(theme::POSITIVE_GREEN),
                                        )
                                        .on_hover_text("Click to edit DCA schedule")
                                        .clicked()
                                    {
                                        action = HoldingsAction::ConfigureDca(h.asset.clone());
                                    }
                                }
                                Some(_) => {
                                    if ui
                                        .small_button(
                                            RichText::new("Paused")
                                                .size(11.0)
                                                .color(theme::TEXT_MUTED),
                                        )
                                        .on_hover_text("Click to edit DCA schedule")
                                        .clicked()
                                    {
                                        action = HoldingsAction::ConfigureDca(h.asset.clone());
                                    }
                                }
                                None => {
                                    if ui
                                        .small_button(
                                            RichText::new("Set DCA")
                                                .size(11.0)
                                                .color(theme::TEXT_SECONDARY),
                                        )
                                        .on_hover_text("Configure recurring DCA date for this asset")
                                        .clicked()
                                    {
                                        action = HoldingsAction::ConfigureDca(h.asset.clone());
                                    }
                                }
                            }
                        });

                        row.col(|ui| {
                            if ui
                                .small_button(RichText::new("+ Buy").color(theme::ACCENT_CYAN))
                                .on_hover_text(format!(
                                    "Add another purchase for {}",
                                    h.asset.display_code()
                                ))
                                .clicked()
                            {
                                action = HoldingsAction::QuickAddPurchase(h.asset.clone());
                            }
                        });
                    });
                }
            });
            });
    });

    action
}

fn truncate(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let cut: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{cut}…")
    }
}
