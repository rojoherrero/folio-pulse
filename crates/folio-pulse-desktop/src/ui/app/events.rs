use super::FolioPulseApp;
use folio_pulse_core::domain::csv_import::{TEMPLATE_CSV, export_transactions_csv};
use folio_pulse_core::services::portfolio_service::DashboardData;
use crate::worker::{WorkerCommand, WorkerEvent};
use crate::ui::{file_dialog, theme};
use chrono::Local;
use std::path::PathBuf;

pub(super) enum DialogEvent {
    CsvPicked(Result<Option<(String, String)>, String>),
    CsvSaved {
        label: &'static str,
        result: Result<Option<PathBuf>, String>,
    },
}

impl FolioPulseApp {
    pub(super) fn process_worker_events(&mut self) {
        for event in self.worker.poll_events() {
            match event {
                WorkerEvent::DashboardLoaded(data) => {
                    let has_txs = !data.transactions.is_empty();
                    self.apply_dashboard_data(data);
                    if !self.sync_config_initialized {
                        self.sync_config_initialized = true;
                        self.apply_sync_config_from_settings();
                    }
                    if !self.initial_refresh_sent && has_txs {
                        self.initial_refresh_sent = true;
                        self.is_refreshing = true;
                        self.worker
                            .send(WorkerCommand::RefreshMarketData { force: false });
                    }
                }
                WorkerEvent::RefreshFinished {
                    data,
                    refreshed_count,
                    skipped_cached_count,
                    warnings,
                } => {
                    self.is_refreshing = false;
                    self.apply_dashboard_data(data);
                    if !warnings.is_empty() {
                        self.status_banner = Some((
                            format!("Partial refresh — {}", warnings.join(" | ")),
                            theme::WARNING_AMBER,
                        ));
                    } else if refreshed_count > 0 {
                        self.status_banner = Some((
                            format!("Updated {refreshed_count} asset(s) from market APIs."),
                            theme::POSITIVE_GREEN,
                        ));
                    } else if skipped_cached_count > 0 {
                        self.status_banner = Some((
                            format!(
                                "Using fresh SQLite cache ({skipped_cached_count} asset(s) within {}m TTL).",
                                self.settings.cache_ttl_minutes
                            ),
                            theme::TEXT_SECONDARY,
                        ));
                    }
                }
                WorkerEvent::IsinResolved(res) => {
                    self.purchase_modal.apply_isin_resolution(res);
                }
                WorkerEvent::CryptoSearched(res) => {
                    self.purchase_modal.apply_crypto_results(res);
                }
                WorkerEvent::HistoricalPriceFound {
                    requested_date,
                    result,
                } => {
                    self.purchase_modal
                        .apply_historical_price(requested_date, result);
                }
                WorkerEvent::TransactionSaved { data, message } => {
                    self.apply_dashboard_data(data);
                    if self.purchase_modal.keep_open_after_save {
                        self.purchase_modal.keep_open_after_save = false;
                        self.purchase_modal.prepare_for_next_entry();
                    } else {
                        self.purchase_modal.open = false;
                    }
                    self.status_banner = Some((message, theme::POSITIVE_GREEN));
                    self.is_refreshing = true;
                    self.worker
                        .send(WorkerCommand::RefreshMarketData { force: false });
                }
                WorkerEvent::CsvAssetsResolved(map) => {
                    self.csv_modal.apply_resolved_assets(map);
                }
                WorkerEvent::CsvImported {
                    data,
                    imported_count,
                    new_assets_count,
                } => {
                    self.apply_dashboard_data(data);
                    self.csv_modal.close();
                    let msg = if new_assets_count > 0 {
                        format!(
                            "Imported {imported_count} transaction(s) ({new_assets_count} new asset(s)). Refreshing market prices…"
                        )
                    } else {
                        format!(
                            "Imported {imported_count} transaction(s). Refreshing market prices…"
                        )
                    };
                    self.status_banner = Some((msg, theme::POSITIVE_GREEN));
                    self.is_refreshing = true;
                    self.worker
                        .send(WorkerCommand::RefreshMarketData { force: false });
                }
                WorkerEvent::SettingsSaved(saved) => {
                    self.settings = saved;
                    self.status_banner =
                        Some(("Settings saved to SQLite.".into(), theme::POSITIVE_GREEN));
                }
                WorkerEvent::Error(err) => {
                    self.is_refreshing = false;
                    self.purchase_modal.looking_up_isin = false;
                    self.purchase_modal.searching_crypto = false;
                    self.purchase_modal.looking_up_price = false;
                    self.csv_modal.importing = false;
                    if self.purchase_modal.open {
                        self.purchase_modal.error_message = Some(err.clone());
                    }
                    if self.csv_modal.open {
                        self.csv_modal.error_message = Some(err.clone());
                    }
                    self.status_banner = Some((err, theme::NEGATIVE_RED));
                }
            }
        }
    }

    pub(super) fn apply_dashboard_data(&mut self, data: DashboardData) {
        self.summary = data.summary;
        self.assets = data.assets;
        self.transactions = data.transactions;
        self.dca_plans = data.dca_plans;
        self.dca_schedule = data.dca_schedule;
        self.buy_markers = data.buy_markers;
        self.settings = data.settings;
    }

    pub(super) fn process_dialog_events(&mut self) {
        while let Ok(evt) = self.dialog_rx.try_recv() {
            match evt {
                DialogEvent::CsvPicked(Ok(Some((name, content)))) => {
                    self.open_csv_preview(name, &content);
                }
                DialogEvent::CsvPicked(Ok(None)) => {}
                DialogEvent::CsvPicked(Err(err)) => {
                    self.status_banner = Some((err, theme::NEGATIVE_RED));
                }
                DialogEvent::CsvSaved { label, result } => match result {
                    Ok(Some(path)) => {
                        self.status_banner = Some((
                            format!("{label} {}", path.display()),
                            theme::POSITIVE_GREEN,
                        ));
                    }
                    Ok(None) => {}
                    Err(err) => {
                        self.status_banner = Some((err, theme::NEGATIVE_RED));
                    }
                },
            }
        }
    }

    pub(super) fn open_csv_picker(&mut self, ctx: &egui::Context) {
        let tx = self.dialog_tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let res = file_dialog::pick_csv_file();
            let _ = tx.send(DialogEvent::CsvPicked(res));
            ctx.request_repaint();
        });
    }

    pub(super) fn open_csv_preview(&mut self, filename: String, content: &str) {
        match self
            .csv_modal
            .load_csv(filename, content, &self.assets, &self.transactions)
        {
            Ok(unknown_ids) => {
                if !unknown_ids.is_empty() {
                    self.worker
                        .send(WorkerCommand::ResolveCsvAssets(unknown_ids));
                }
            }
            Err(err) => {
                self.status_banner = Some((format!("CSV error: {err}"), theme::NEGATIVE_RED));
            }
        }
    }

    pub(super) fn export_csv(&mut self, ctx: &egui::Context) {
        match export_transactions_csv(&self.transactions, &self.assets) {
            Ok(csv_text) => {
                let default_name = format!("folio-pulse-{}.csv", Local::now().format("%Y-%m-%d"));
                let tx = self.dialog_tx.clone();
                let ctx = ctx.clone();
                std::thread::spawn(move || {
                    let result = file_dialog::save_csv_file(&default_name, &csv_text);
                    let _ = tx.send(DialogEvent::CsvSaved {
                        label: "Exported CSV to",
                        result,
                    });
                    ctx.request_repaint();
                });
            }
            Err(err) => {
                self.status_banner = Some((err, theme::NEGATIVE_RED));
            }
        }
    }

    pub(super) fn download_csv_template(&mut self, ctx: &egui::Context) {
        let tx = self.dialog_tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = file_dialog::save_csv_file("folio-pulse-template.csv", TEMPLATE_CSV);
            let _ = tx.send(DialogEvent::CsvSaved {
                label: "Saved CSV template to",
                result,
            });
            ctx.request_repaint();
        });
    }

    pub(super) fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        if let Some(file) = dropped.into_iter().next() {
            if let Some(path) = file.path {
                match file_dialog::read_csv_path(&path) {
                    Ok((name, content)) => self.open_csv_preview(name, &content),
                    Err(err) => {
                        self.status_banner = Some((err, theme::NEGATIVE_RED));
                    }
                }
            } else if let Some(bytes) = file.bytes {
                match String::from_utf8(bytes.to_vec()) {
                    Ok(content) => {
                        let name = if file.name.is_empty() {
                            "dropped.csv".into()
                        } else {
                            file.name
                        };
                        self.open_csv_preview(name, &content);
                    }
                    Err(e) => {
                        self.status_banner = Some((
                            format!("Dropped file is not valid UTF-8: {e}"),
                            theme::NEGATIVE_RED,
                        ));
                    }
                }
            }
        }
    }
}
