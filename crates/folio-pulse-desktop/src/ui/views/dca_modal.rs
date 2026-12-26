use folio_pulse_core::domain::asset::Asset;
use folio_pulse_core::domain::dca::{DcaFrequency, DcaPlan, ordinal, weekday_name};
use crate::ui::theme;
use chrono::{NaiveDate, Utc};
use egui::{ComboBox, Context, RichText, Window};

#[derive(Default)]
pub struct DcaModalState {
    pub open: bool,
    pub asset: Option<Asset>,
    pub has_existing_plan: bool,
    pub enabled: bool,
    pub frequency: Option<DcaFrequency>,
    pub day_of_month: u8,
    pub weekday: u8,
    pub anchor_date_input: String,
    pub amount_eur_input: String,
    pub roll_to_next_business_day: bool,
    pub error_message: Option<String>,
}

impl DcaModalState {
    pub fn open_for(&mut self, asset: &Asset, existing: Option<&DcaPlan>) {
        let today = Utc::now().date_naive();
        let plan = existing
            .cloned()
            .unwrap_or_else(|| DcaPlan::default_for_asset(asset.id.clone(), today));

        self.open = true;
        self.asset = Some(asset.clone());
        self.has_existing_plan = existing.is_some();
        self.enabled = plan.enabled;
        self.frequency = Some(plan.frequency);
        self.day_of_month = plan.day_of_month;
        self.weekday = plan.weekday;
        self.anchor_date_input = plan.anchor_date.format("%Y-%m-%d").to_string();
        self.amount_eur_input = plan
            .amount_eur
            .map(|a| format!("{a:.2}"))
            .unwrap_or_default();
        self.roll_to_next_business_day = plan.roll_to_next_business_day;
        self.error_message = None;
    }

    fn preview_plan(&self) -> Option<DcaPlan> {
        let asset = self.asset.as_ref()?;
        let anchor_date = NaiveDate::parse_from_str(self.anchor_date_input.trim(), "%Y-%m-%d")
            .unwrap_or_else(|_| Utc::now().date_naive());
        Some(DcaPlan {
            asset_id: asset.id.clone(),
            enabled: self.enabled,
            frequency: self.frequency.unwrap_or(DcaFrequency::Monthly),
            day_of_month: self.day_of_month,
            weekday: self.weekday,
            anchor_date,
            amount_eur: None,
            roll_to_next_business_day: self.roll_to_next_business_day,
        })
    }
}

pub enum DcaModalAction {
    None,
    Save(DcaPlan),
    Delete(String),
}

pub fn render_dca_modal(ctx: &Context, state: &mut DcaModalState) -> DcaModalAction {
    if !state.open {
        return DcaModalAction::None;
    }
    let Some(asset) = state.asset.clone() else {
        state.open = false;
        return DcaModalAction::None;
    };

    let mut action = DcaModalAction::None;
    let mut keep_open = state.open;
    let mut close_requested = false;

    Window::new(format!("DCA Schedule — {}", asset.display_code()))
        .open(&mut keep_open)
        .collapsible(false)
        .resizable(false)
        .default_width(470.0)
        .show(ctx, |ui| {
            ui.label(
                RichText::new(&asset.name)
                    .size(13.5)
                    .strong()
                    .color(theme::TEXT_PRIMARY),
            );
            if let Some(isin) = &asset.isin {
                ui.label(
                    RichText::new(format!("{isin} · {}", asset.exchange))
                        .size(11.5)
                        .color(theme::TEXT_MUTED),
                );
            }

            ui.add_space(10.0);
            ui.checkbox(&mut state.enabled, "Enable DCA reminders for this asset");
            ui.add_space(6.0);

            let mut freq = state.frequency.unwrap_or(DcaFrequency::Monthly);

            egui::Grid::new("dca_config_grid")
                .num_columns(2)
                .spacing([12.0, 10.0])
                .show(ui, |ui| {
                    ui.label("Frequency:");
                    ui.horizontal(|ui| {
                        for f in DcaFrequency::ALL {
                            ui.selectable_value(&mut freq, f, f.label());
                        }
                    });
                    ui.end_row();

                    match freq {
                        DcaFrequency::Monthly => {
                            ui.label("Day of month:");
                            let selected_label = if state.day_of_month >= 31 {
                                "Last day of month".to_string()
                            } else {
                                format!("{} of each month", ordinal(state.day_of_month))
                            };
                            ComboBox::from_id_salt("dca_day_of_month")
                                .selected_text(selected_label)
                                .width(190.0)
                                .show_ui(ui, |ui| {
                                    for d in 1..=28_u8 {
                                        ui.selectable_value(
                                            &mut state.day_of_month,
                                            d,
                                            format!("{} of each month", ordinal(d)),
                                        );
                                    }
                                    ui.selectable_value(
                                        &mut state.day_of_month,
                                        31,
                                        "Last day of month",
                                    );
                                });
                            ui.end_row();
                        }
                        DcaFrequency::Weekly | DcaFrequency::Biweekly => {
                            ui.label("Day of week:");
                            ComboBox::from_id_salt("dca_weekday")
                                .selected_text(weekday_name(state.weekday))
                                .width(160.0)
                                .show_ui(ui, |ui| {
                                    for wd in 0..=6_u8 {
                                        ui.selectable_value(
                                            &mut state.weekday,
                                            wd,
                                            weekday_name(wd),
                                        );
                                    }
                                });
                            ui.end_row();

                            if freq == DcaFrequency::Biweekly {
                                ui.label("Start / Anchor date:");
                                ui.add(
                                    egui::TextEdit::singleline(&mut state.anchor_date_input)
                                        .desired_width(130.0)
                                        .hint_text("YYYY-MM-DD"),
                                );
                                ui.end_row();
                            }
                        }
                    }

                    ui.label("Default EUR amount:");
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut state.amount_eur_input)
                                .desired_width(120.0)
                                .hint_text("Optional, e.g. 300"),
                        );
                        ui.label(
                            RichText::new("€ (enables 1-click Log DCA)")
                                .size(11.5)
                                .color(theme::TEXT_MUTED),
                        );
                    });
                    ui.end_row();
                });

            state.frequency = Some(freq);

            ui.add_space(6.0);
            ui.checkbox(
                &mut state.roll_to_next_business_day,
                "Roll weekends & European market holidays to next labour day",
            );

            // Live next-date preview
            if let Some(preview) = state.preview_plan() {
                let today = Utc::now().date_naive();
                let (nominal, effective) = preview.next_occurrence_after(today - chrono::Duration::days(1));
                let preview_text = if effective != nominal {
                    format!(
                        "Next DCA date: {} (rolled from {})",
                        effective.format("%a, %Y-%m-%d"),
                        nominal.format("%Y-%m-%d")
                    )
                } else {
                    format!("Next DCA date: {}", effective.format("%a, %Y-%m-%d"))
                };
                ui.add_space(6.0);
                ui.label(
                    RichText::new(preview_text)
                        .size(12.5)
                        .color(theme::ACCENT_CYAN),
                );
            }

            if let Some(err) = &state.error_message {
                ui.add_space(6.0);
                ui.label(RichText::new(err).size(12.0).color(theme::NEGATIVE_RED));
            }

            ui.add_space(12.0);
            ui.separator();
            ui.add_space(8.0);

            ui.horizontal(|ui| {
                if state.has_existing_plan
                    && ui
                        .button(RichText::new("Remove Plan").color(theme::NEGATIVE_RED))
                        .clicked()
                {
                    action = DcaModalAction::Delete(asset.id.clone());
                    close_requested = true;
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(RichText::new("Save Schedule").strong()).clicked() {
                        match build_dca_plan(&asset.id, state) {
                            Ok(plan) => {
                                state.error_message = None;
                                action = DcaModalAction::Save(plan);
                                close_requested = true;
                            }
                            Err(e) => {
                                state.error_message = Some(e);
                            }
                        }
                    }
                    if ui.button("Cancel").clicked() {
                        close_requested = true;
                    }
                });
            });
        });

    state.open = keep_open && !close_requested;
    action
}

fn build_dca_plan(asset_id: &str, state: &DcaModalState) -> Result<DcaPlan, String> {
    let anchor_date = if state.anchor_date_input.trim().is_empty() {
        Utc::now().date_naive()
    } else {
        NaiveDate::parse_from_str(state.anchor_date_input.trim(), "%Y-%m-%d")
            .map_err(|_| "Anchor date must use YYYY-MM-DD format.".to_string())?
    };

    let amount_eur = if state.amount_eur_input.trim().is_empty() {
        None
    } else {
        let cleaned = state.amount_eur_input.trim().replace(',', ".");
        let v = cleaned
            .parse::<f64>()
            .map_err(|_| "Default EUR amount must be a valid number.".to_string())?;
        if v <= 0.0 || !v.is_finite() {
            return Err("Default EUR amount must be greater than zero.".into());
        }
        Some(v)
    };

    Ok(DcaPlan {
        asset_id: asset_id.to_string(),
        enabled: state.enabled,
        frequency: state.frequency.unwrap_or(DcaFrequency::Monthly),
        day_of_month: state.day_of_month,
        weekday: state.weekday,
        anchor_date,
        amount_eur,
        roll_to_next_business_day: state.roll_to_next_business_day,
    })
}
