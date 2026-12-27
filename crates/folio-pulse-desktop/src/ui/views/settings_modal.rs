use folio_pulse_core::ports::repository::AppSettings;
use crate::ui::theme;
use egui::{Context, RichText, Window};
use std::path::Path;

pub struct SettingsModalState {
    pub open: bool,
    pub eulerpool_api_key: String,
    pub coingecko_api_key: String,
    pub cache_ttl_input: String,
    pub show_keys: bool,
    pub error_message: Option<String>,
    base_settings: AppSettings,
}

impl Default for SettingsModalState {
    fn default() -> Self {
        Self {
            open: false,
            eulerpool_api_key: String::new(),
            coingecko_api_key: String::new(),
            cache_ttl_input: "180".into(),
            show_keys: false,
            error_message: None,
            base_settings: AppSettings::default(),
        }
    }
}

impl SettingsModalState {
    pub fn open_with(&mut self, settings: &AppSettings) {
        self.open = true;
        self.eulerpool_api_key = settings.eulerpool_api_key.clone();
        self.coingecko_api_key = settings.coingecko_api_key.clone();
        self.cache_ttl_input = settings.cache_ttl_minutes.to_string();
        self.error_message = None;
        self.base_settings = settings.clone();
    }
}

pub enum SettingsModalAction {
    None,
    Save(AppSettings),
}

pub fn render_settings_modal(
    ctx: &Context,
    state: &mut SettingsModalState,
    db_path: &Path,
) -> SettingsModalAction {
    if !state.open {
        return SettingsModalAction::None;
    }

    let mut action = SettingsModalAction::None;
    let mut keep_open = state.open;
    let mut close_requested = false;

    Window::new("Settings & Data Sources")
        .open(&mut keep_open)
        .collapsible(false)
        .resizable(false)
        .default_width(500.0)
        .show(ctx, |ui| {
            ui.label(
                RichText::new("API Keys (stored locally in SQLite, never committed to Git)")
                    .size(13.0)
                    .strong()
                    .color(theme::TEXT_PRIMARY),
            );
            ui.add_space(6.0);

            egui::Grid::new("settings_grid")
                .num_columns(2)
                .spacing([12.0, 10.0])
                .show(ui, |ui| {
                    ui.label("Eulerpool API Key:");
                    ui.add(
                        egui::TextEdit::singleline(&mut state.eulerpool_api_key)
                            .password(!state.show_keys)
                            .desired_width(300.0)
                            .hint_text("Required for European ETF/ETC EUR prices"),
                    );
                    ui.end_row();

                    ui.label("CoinGecko Demo Key:");
                    ui.add(
                        egui::TextEdit::singleline(&mut state.coingecko_api_key)
                            .password(!state.show_keys)
                            .desired_width(300.0)
                            .hint_text("Optional (public keyless API works out of the box)"),
                    );
                    ui.end_row();

                    ui.label("Cache TTL (minutes):");
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut state.cache_ttl_input)
                                .desired_width(80.0),
                        );
                        ui.label(
                            RichText::new("180 min = ~3–4 auto-refreshes/day")
                                .size(11.5)
                                .color(theme::TEXT_MUTED),
                        );
                    });
                    ui.end_row();
                });

            ui.checkbox(&mut state.show_keys, "Reveal API keys");

            ui.add_space(8.0);
            ui.separator();
            ui.add_space(6.0);

            ui.label(
                RichText::new(format!("SQLite database: {}", db_path.display()))
                    .size(11.5)
                    .color(theme::TEXT_MUTED),
            );
            ui.label(
                RichText::new(
                    "Environment variables EULERPOOL_API_KEY and COINGECKO_API_KEY are also supported when left empty here.",
                )
                .size(11.5)
                .color(theme::TEXT_MUTED),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new(
                    "Market data attribution: European ETF/ETC prices powered by Eulerpool · ISIN mapping by OpenFIGI · Bitcoin prices by CoinGecko.",
                )
                .size(11.0)
                .color(theme::TEXT_MUTED),
            );

            if let Some(err) = &state.error_message {
                ui.add_space(6.0);
                ui.label(RichText::new(err).size(12.0).color(theme::NEGATIVE_RED));
            }

            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui.button("Cancel").clicked() {
                    close_requested = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(RichText::new("Save Settings").strong()).clicked() {
                        match state.cache_ttl_input.trim().parse::<u64>() {
                            Ok(ttl) if ttl >= 1 => {
                                state.error_message = None;
                                action = SettingsModalAction::Save(AppSettings {
                                    eulerpool_api_key: state.eulerpool_api_key.trim().to_string(),
                                    coingecko_api_key: state.coingecko_api_key.trim().to_string(),
                                    cache_ttl_minutes: ttl,
                                    ..state.base_settings.clone()
                                });
                                close_requested = true;
                            }
                            _ => {
                                state.error_message =
                                    Some("Cache TTL must be a positive whole number of minutes.".into());
                            }
                        }
                    }
                });
            });
        });

    state.open = keep_open && !close_requested;
    action
}
