use crate::domain::asset::Asset;
use crate::domain::csv_import::{TEMPLATE_CSV, export_transactions_csv};
use crate::domain::portfolio::PortfolioSummary;
use crate::domain::transaction::Transaction;
use crate::ports::repository::AppSettings;
use crate::services::worker::{WorkerCommand, WorkerEvent, WorkerHandle};
use crate::ui::components::donut_chart::AllocationTab;
use crate::ui::components::performance_chart::ChartRange;
use crate::ui::file_dialog;
use crate::ui::theme;
use crate::ui::views::csv_import_modal::{
    CsvImportModalAction, CsvImportModalState, render_csv_import_modal,
};
use crate::ui::views::dashboard::{DashboardAction, render_dashboard};
use crate::ui::views::purchase_modal::{
    PurchaseModalAction, PurchaseModalState, render_purchase_modal,
};
use crate::ui::views::settings_modal::{
    SettingsModalAction, SettingsModalState, render_settings_modal,
};
use crate::ui::views::transactions::{TransactionsAction, render_transactions};
use chrono::Local;
use egui::{Color32, Margin, RichText};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};

enum DialogEvent {
    CsvPicked(Result<Option<(String, String)>, String>),
    CsvSaved {
        label: &'static str,
        result: Result<Option<PathBuf>, String>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveView {
    Dashboard,
    Transactions,
}

pub struct FolioPulseApp {
    worker: WorkerHandle,
    db_path: PathBuf,
    active_view: ActiveView,
    summary: PortfolioSummary,
    assets: Vec<Asset>,
    transactions: Vec<Transaction>,
    settings: AppSettings,
    chart_range: ChartRange,
    allocation_tab: AllocationTab,
    purchase_modal: PurchaseModalState,
    csv_modal: CsvImportModalState,
    settings_modal: SettingsModalState,
    is_refreshing: bool,
    status_banner: Option<(String, Color32)>,
    initial_refresh_sent: bool,
    dialog_tx: Sender<DialogEvent>,
    dialog_rx: Receiver<DialogEvent>,
}

impl FolioPulseApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        worker: WorkerHandle,
        db_path: PathBuf,
    ) -> Self {
        theme::apply_theme(&cc.egui_ctx);
        worker.bind_egui_context(cc.egui_ctx.clone());
        worker.send(WorkerCommand::LoadDashboard);
        let (dialog_tx, dialog_rx) = mpsc::channel();

        Self {
            worker,
            db_path,
            active_view: ActiveView::Dashboard,
            summary: PortfolioSummary::default(),
            assets: Vec::new(),
            transactions: Vec::new(),
            settings: AppSettings::default(),
            chart_range: ChartRange::All,
            allocation_tab: AllocationTab::Asset,
            purchase_modal: PurchaseModalState::default(),
            csv_modal: CsvImportModalState::default(),
            settings_modal: SettingsModalState::default(),
            is_refreshing: false,
            status_banner: None,
            initial_refresh_sent: false,
            dialog_tx,
            dialog_rx,
        }
    }

    fn process_worker_events(&mut self) {
        for event in self.worker.poll_events() {
            match event {
                WorkerEvent::DashboardLoaded(data) => {
                    let has_txs = !data.transactions.is_empty();
                    self.apply_dashboard_data(data);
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
                    ..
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
                    // Fetch latest quote & history for the newly updated portfolio.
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
                        format!("Imported {imported_count} transaction(s). Refreshing market prices…")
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

    fn apply_dashboard_data(&mut self, data: crate::services::portfolio_service::DashboardData) {
        self.summary = data.summary;
        self.assets = data.assets;
        self.transactions = data.transactions;
        self.settings = data.settings;
    }

    fn process_dialog_events(&mut self) {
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

    fn open_csv_picker(&mut self, ctx: &egui::Context) {
        let tx = self.dialog_tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let res = file_dialog::pick_csv_file();
            let _ = tx.send(DialogEvent::CsvPicked(res));
            ctx.request_repaint();
        });
    }

    fn open_csv_preview(&mut self, filename: String, content: &str) {
        match self
            .csv_modal
            .load_csv(filename, content, &self.assets, &self.transactions)
        {
            Ok(unknown_ids) => {
                if !unknown_ids.is_empty() {
                    self.worker.send(WorkerCommand::ResolveCsvAssets(unknown_ids));
                }
            }
            Err(err) => {
                self.status_banner = Some((format!("CSV error: {err}"), theme::NEGATIVE_RED));
            }
        }
    }

    fn export_csv(&mut self, ctx: &egui::Context) {
        match export_transactions_csv(&self.transactions, &self.assets) {
            Ok(csv_text) => {
                let default_name = format!(
                    "folio-pulse-{}.csv",
                    Local::now().format("%Y-%m-%d")
                );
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

    fn download_csv_template(&mut self, ctx: &egui::Context) {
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

    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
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

impl eframe::App for FolioPulseApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.process_worker_events();
        self.process_dialog_events();
        self.handle_dropped_files(ctx);

        // Top navigation bar
        egui::TopBottomPanel::top("top_nav")
            .frame(
                egui::Frame::new()
                    .fill(theme::BG_PANEL)
                    .inner_margin(Margin::symmetric(18, 10))
                    .stroke(egui::Stroke::new(1.0_f32, theme::BORDER_SUBTLE)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Folio Pulse")
                            .size(18.0)
                            .strong()
                            .color(theme::TEXT_PRIMARY),
                    );
                    ui.label(
                        RichText::new("EUR")
                            .size(11.0)
                            .strong()
                            .color(theme::ACCENT_CYAN),
                    );

                    ui.add_space(20.0);
                    if ui
                        .selectable_label(
                            self.active_view == ActiveView::Dashboard,
                            RichText::new("Overview").size(13.5),
                        )
                        .clicked()
                    {
                        self.active_view = ActiveView::Dashboard;
                    }
                    if ui
                        .selectable_label(
                            self.active_view == ActiveView::Transactions,
                            RichText::new("Transactions").size(13.5),
                        )
                        .clicked()
                    {
                        self.active_view = ActiveView::Transactions;
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Settings").clicked() {
                            self.settings_modal.open_with(&self.settings);
                        }

                        let refresh_label = if self.is_refreshing {
                            "Refreshing…"
                        } else {
                            "Refresh Prices"
                        };
                        if ui
                            .add_enabled(!self.is_refreshing, egui::Button::new(refresh_label))
                            .clicked()
                        {
                            self.is_refreshing = true;
                            self.worker
                                .send(WorkerCommand::RefreshMarketData { force: true });
                        }

                        if ui
                            .button(RichText::new("+ Add Purchase").strong())
                            .clicked()
                        {
                            self.purchase_modal.open_fresh();
                        }

                        if ui.button("Import CSV").clicked() {
                            self.open_csv_picker(ctx);
                        }

                        if let Some(updated) = self.summary.last_updated {
                            let local = updated.with_timezone(&Local);
                            ui.label(
                                RichText::new(format!("Updated {}", local.format("%H:%M")))
                                    .size(11.5)
                                    .color(theme::TEXT_MUTED),
                            );
                        }
                    });
                });
            });

        // Subtle footer with attribution & status banner.
        egui::TopBottomPanel::bottom("footer")
            .frame(
                egui::Frame::new()
                    .fill(theme::BG_PANEL)
                    .inner_margin(Margin::symmetric(18, 6))
                    .stroke(egui::Stroke::new(1.0_f32, theme::BORDER_SUBTLE)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if let Some((msg, color)) = &self.status_banner {
                        ui.label(RichText::new(msg).size(11.5).color(*color));
                        if ui.small_button("×").clicked() {
                            self.status_banner = None;
                        }
                    } else {
                        ui.label(
                            RichText::new("Local SQLite · EUR Portfolio")
                                .size(11.5)
                                .color(theme::TEXT_MUTED),
                        );
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new("Data: Eulerpool · CoinGecko · OpenFIGI")
                                .size(11.0)
                                .color(theme::TEXT_MUTED),
                        );
                    });
                });
            });

        // Main scrollable workspace
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(theme::BG_CANVAS)
                    .inner_margin(Margin::same(18)),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| match self.active_view {
                    ActiveView::Dashboard => {
                        let has_key = !self.settings.eulerpool_api_key.trim().is_empty();
                        match render_dashboard(
                            ui,
                            &self.summary,
                            &mut self.chart_range,
                            &mut self.allocation_tab,
                            has_key,
                        ) {
                            DashboardAction::None => {}
                            DashboardAction::OpenAddPurchase => {
                                self.purchase_modal.open_fresh();
                            }
                            DashboardAction::OpenAddPurchaseForAsset(asset) => {
                                self.purchase_modal.open_for_asset(&asset);
                            }
                            DashboardAction::ImportCsv => {
                                self.open_csv_picker(ctx);
                            }
                            DashboardAction::OpenSettings => {
                                self.settings_modal.open_with(&self.settings);
                            }
                        }
                    }
                    ActiveView::Transactions => {
                        match render_transactions(ui, &self.assets, &self.transactions) {
                            TransactionsAction::None => {}
                            TransactionsAction::OpenAddPurchase => {
                                self.purchase_modal.open_fresh();
                            }
                            TransactionsAction::ImportCsv => {
                                self.open_csv_picker(ctx);
                            }
                            TransactionsAction::ExportCsv => {
                                self.export_csv(ctx);
                            }
                            TransactionsAction::DownloadTemplate => {
                                self.download_csv_template(ctx);
                            }
                            TransactionsAction::DeleteTransaction(id) => {
                                self.worker.send(WorkerCommand::DeleteTransaction(id));
                            }
                        }
                    }
                });
            });

        // Modals
        match render_purchase_modal(ctx, &mut self.purchase_modal, &self.assets) {
            PurchaseModalAction::None => {}
            PurchaseModalAction::ResolveIsin(isin) => {
                self.worker.send(WorkerCommand::ResolveIsin(isin));
            }
            PurchaseModalAction::SearchCrypto(q) => {
                self.worker.send(WorkerCommand::SearchCrypto(q));
            }
            PurchaseModalAction::LookupPrice { asset, date } => {
                self.worker
                    .send(WorkerCommand::LookupHistoricalPrice { asset, date });
            }
            PurchaseModalAction::Submit {
                request,
                add_another,
            } => {
                self.purchase_modal.keep_open_after_save = add_another;
                self.worker.send(WorkerCommand::RecordTransaction(request));
            }
        }

        match render_csv_import_modal(ctx, &mut self.csv_modal, &self.assets, &self.transactions) {
            CsvImportModalAction::None => {}
            CsvImportModalAction::ResolveAssets(ids) => {
                self.worker.send(WorkerCommand::ResolveCsvAssets(ids));
            }
            CsvImportModalAction::Import {
                assets,
                transactions,
            } => {
                self.worker.send(WorkerCommand::ImportCsvTransactions {
                    assets,
                    transactions,
                });
            }
        }

        match render_settings_modal(ctx, &mut self.settings_modal, &self.db_path) {
            SettingsModalAction::None => {}
            SettingsModalAction::Save(new_settings) => {
                self.worker.send(WorkerCommand::SaveSettings(new_settings));
            }
        }

        // Drag-and-drop hover overlay
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            let screen = ctx.screen_rect();
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::new("csv_drop_overlay"),
            ));
            painter.rect_filled(
                screen,
                egui::CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(13, 17, 23, 200),
            );
            painter.text(
                screen.center(),
                egui::Align2::CENTER_CENTER,
                "Drop CSV file to preview & import transactions",
                egui::FontId::proportional(22.0),
                theme::ACCENT_CYAN,
            );
        }
    }
}
