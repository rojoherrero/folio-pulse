use folio_pulse_core::domain::asset::Asset;
use folio_pulse_core::domain::dca::{DcaPlan, DcaScheduleItem, DcaStatus};
use folio_pulse_core::domain::money::format_eur;
use crate::ui::theme;
use chrono::NaiveDate;
use egui::{Align, Color32, CornerRadius, Layout, Margin, RichText, Stroke, Ui};

pub enum DcaBannerAction {
    None,
    OneClickLog {
        asset_id: String,
        scheduled_date: NaiveDate,
        amount_eur: f64,
    },
    OpenPrefilledBuy {
        asset: Asset,
        scheduled_date: NaiveDate,
        default_amount: Option<f64>,
    },
    EditPlan {
        asset: Asset,
        plan: DcaPlan,
    },
}

pub fn render_dca_banner(
    ui: &mut Ui,
    items: &[DcaScheduleItem],
    is_busy: bool,
) -> DcaBannerAction {
    if items.is_empty() {
        return DcaBannerAction::None;
    }

    let mut action = DcaBannerAction::None;
    let due_count = items.iter().filter(|i| i.is_due_or_overdue()).count();

    theme::card_frame().show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("DCA Schedule")
                    .size(14.5)
                    .strong()
                    .color(theme::TEXT_PRIMARY),
            );
            if due_count > 0 {
                egui::Frame::new()
                    .fill(Color32::from_rgba_unmultiplied(245, 158, 11, 45))
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(Margin::symmetric(6, 2))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(format!("{due_count} due"))
                                .size(11.0)
                                .strong()
                                .color(theme::WARNING_AMBER),
                        );
                    });
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new("Weekends & European holidays roll to next labour day")
                        .size(11.5)
                        .color(theme::TEXT_MUTED),
                );
            });
        });

        ui.add_space(10.0);

        let avail_w = ui.available_width();
        let gap = 10.0_f32;
        let min_card_w = 270.0_f32;
        let max_cols = ((avail_w + gap) / (min_card_w + gap)).floor().max(1.0) as usize;
        let cols = max_cols.min(items.len()).clamp(1, 3);
        let card_w = ((avail_w - gap * (cols.saturating_sub(1)) as f32) / cols as f32).max(200.0);
        let card_h = 58.0_f32;

        for (row_idx, chunk) in items.chunks(cols).enumerate() {
            if row_idx > 0 {
                ui.add_space(8.0);
            }
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for item in chunk {
                    ui.allocate_ui_with_layout(
                        egui::vec2(card_w, card_h),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_min_width(card_w);
                            ui.set_max_width(card_w);
                            let card_act = render_dca_item_card(ui, item, card_w, is_busy);
                            if !matches!(card_act, DcaBannerAction::None) {
                                action = card_act;
                            }
                        },
                    );
                }
            });
        }
    });

    action
}

fn render_dca_item_card(
    ui: &mut Ui,
    item: &DcaScheduleItem,
    card_w: f32,
    is_busy: bool,
) -> DcaBannerAction {
    let mut action = DcaBannerAction::None;

    let (border_col, status_text, status_col) = match item.status {
        DcaStatus::DueToday => (
            theme::POSITIVE_GREEN,
            "Due today".to_string(),
            theme::POSITIVE_GREEN,
        ),
        DcaStatus::Overdue { days } => (
            theme::WARNING_AMBER,
            if days == 1 {
                "Overdue 1 day".to_string()
            } else {
                format!("Overdue {days} days")
            },
            theme::WARNING_AMBER,
        ),
        DcaStatus::Upcoming { days } => (
            theme::BORDER_SUBTLE,
            if days == 1 {
                "Tomorrow".to_string()
            } else {
                format!("In {days} days")
            },
            theme::TEXT_SECONDARY,
        ),
    };

    let inner_w = (card_w - 26.0).max(160.0);
    egui::Frame::new()
        .fill(theme::BG_ELEVATED)
        .stroke(Stroke::new(1.0_f32, border_col))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_min_width(inner_w);
            ui.set_max_width(inner_w);

            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(item.asset.display_code())
                                .strong()
                                .size(13.0)
                                .color(theme::TEXT_PRIMARY),
                        );
                        ui.label(
                            RichText::new(&status_text)
                                .size(11.5)
                                .strong()
                                .color(status_col),
                        );
                    });
                    let date_str = if item.was_rolled() {
                        format!(
                            "{} (from {})",
                            item.scheduled_date.format("%a %b %d"),
                            item.nominal_date.format("%b %d")
                        )
                    } else {
                        item.scheduled_date.format("%a %b %d").to_string()
                    };
                    let subtitle = match item.plan.amount_eur {
                        Some(amt) => format!("{date_str} · {}", format_eur(amt)),
                        None => format!("{date_str} · {}", item.plan.short_label()),
                    };
                    ui.label(RichText::new(subtitle).size(11.5).color(theme::TEXT_MUTED));
                });

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.small_button("Edit").clicked() {
                        action = DcaBannerAction::EditPlan {
                            asset: item.asset.clone(),
                            plan: item.plan.clone(),
                        };
                    }

                    if item.is_due_or_overdue() {
                        if let Some(amt) = item.plan.amount_eur {
                            if ui
                                .add_enabled(
                                    !is_busy,
                                    egui::Button::new(
                                        RichText::new(format!("Log {}", format_eur(amt)))
                                            .strong()
                                            .color(theme::POSITIVE_GREEN),
                                    ),
                                )
                                .on_hover_text(format!(
                                    "Fetch EUR price on {} and record buy automatically",
                                    item.scheduled_date.format("%Y-%m-%d")
                                ))
                                .clicked()
                            {
                                action = DcaBannerAction::OneClickLog {
                                    asset_id: item.asset.id.clone(),
                                    scheduled_date: item.scheduled_date,
                                    amount_eur: amt,
                                };
                            }
                        } else if ui
                            .button(RichText::new("Log DCA…").strong().color(theme::ACCENT_CYAN))
                            .clicked()
                        {
                            action = DcaBannerAction::OpenPrefilledBuy {
                                asset: item.asset.clone(),
                                scheduled_date: item.scheduled_date,
                                default_amount: None,
                            };
                        }
                    }
                });
            });
        });

    action
}
