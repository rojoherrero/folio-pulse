mod chrome;
mod events;
pub(crate) mod sync_events;

use crate::sync_runtime::{DesktopSyncCommand, DesktopSyncHandle};
use crate::ui::components::donut_chart::AllocationTab;
use crate::ui::components::performance_chart::ChartRange;
use crate::ui::theme;
use crate::ui::views::csv_import_modal::{
    CsvImportModalAction, CsvImportModalState, render_csv_import_modal,
};
use crate::ui::views::dashboard::{DashboardAction, render_dashboard};
use crate::ui::views::dca_modal::{DcaModalAction, DcaModalState, render_dca_modal};
use crate::ui::views::purchase_modal::{
    PurchaseModalAction, PurchaseModalState, render_purchase_modal,
};
use crate::ui::views::settings_modal::{
    SettingsModalAction, SettingsModalState, render_settings_modal,
};
use crate::ui::views::sync_modal::{SyncModalState, render_sync_modal};
use crate::ui::views::transactions::{TransactionsAction, render_transactions};
use crate::worker::{WorkerCommand, WorkerHandle};
use egui::{Color32, Margin};
use events::DialogEvent;
use folio_pulse_core::domain::asset::Asset;
use folio_pulse_core::domain::dca::{BuyChartMarker, DcaPlan, DcaScheduleItem};
use folio_pulse_core::domain::portfolio::PortfolioSummary;
use folio_pulse_core::domain::transaction::Transaction;
use folio_pulse_core::ports::repository::AppSettings;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ActiveView {
    Dashboard,
    Transactions,
}

pub struct FolioPulseApp {
    worker: WorkerHandle,
    sync: DesktopSyncHandle,
    db_path: PathBuf,
    active_view: ActiveView,
    summary: PortfolioSummary,
    assets: Vec<Asset>,
    transactions: Vec<Transaction>,
    dca_plans: Vec<DcaPlan>,
    dca_schedule: Vec<DcaScheduleItem>,
    buy_markers: Vec<BuyChartMarker>,
    settings: AppSettings,
    chart_range: ChartRange,
    show_buy_markers: bool,
    allocation_tab: AllocationTab,
    purchase_modal: PurchaseModalState,
    dca_modal: DcaModalState,
    csv_modal: CsvImportModalState,
    settings_modal: SettingsModalState,
    sync_modal: SyncModalState,
    is_refreshing: bool,
    status_banner: Option<(String, Color32)>,
    initial_refresh_sent: bool,
    sync_config_initialized: bool,
    dialog_tx: Sender<DialogEvent>,
    dialog_rx: Receiver<DialogEvent>,
}

impl FolioPulseApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        worker: WorkerHandle,
        sync: DesktopSyncHandle,
        db_path: PathBuf,
    ) -> Self {
        theme::apply_theme(&cc.egui_ctx);
        worker.bind_egui_context(cc.egui_ctx.clone());
        sync.bind_egui_context(cc.egui_ctx.clone());
        worker.send(WorkerCommand::LoadDashboard);
        sync.send(DesktopSyncCommand::RefreshSnapshot);
        let (dialog_tx, dialog_rx) = mpsc::channel();

        Self {
            worker,
            sync,
            db_path,
            active_view: ActiveView::Dashboard,
            summary: PortfolioSummary::default(),
            assets: Vec::new(),
            transactions: Vec::new(),
            dca_plans: Vec::new(),
            dca_schedule: Vec::new(),
            buy_markers: Vec::new(),
            settings: AppSettings::default(),
            chart_range: ChartRange::All,
            show_buy_markers: true,
            allocation_tab: AllocationTab::Asset,
            purchase_modal: PurchaseModalState::default(),
            dca_modal: DcaModalState::default(),
            csv_modal: CsvImportModalState::default(),
            settings_modal: SettingsModalState::default(),
            sync_modal: SyncModalState::default(),
            is_refreshing: false,
            status_banner: None,
            initial_refresh_sent: false,
            sync_config_initialized: false,
            dialog_tx,
            dialog_rx,
        }
    }

    fn render_modals(&mut self, ctx: &egui::Context) {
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

        match render_dca_modal(ctx, &mut self.dca_modal) {
            DcaModalAction::None => {}
            DcaModalAction::Save(plan) => {
                self.worker.send(WorkerCommand::SaveDcaPlan(plan));
            }
            DcaModalAction::Delete(asset_id) => {
                self.worker.send(WorkerCommand::DeleteDcaPlan(asset_id));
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

        let sync_action = render_sync_modal(ctx, &mut self.sync_modal);
        self.handle_sync_modal_action(sync_action);
    }
}

impl eframe::App for FolioPulseApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.process_worker_events();
        self.process_sync_events(ctx);
        self.process_dialog_events();
        self.handle_dropped_files(ctx);

        self.render_top_bar(ctx);
        self.render_footer(ctx);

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
                            &self.dca_plans,
                            &self.dca_schedule,
                            &self.buy_markers,
                            &mut self.chart_range,
                            &mut self.show_buy_markers,
                            &mut self.allocation_tab,
                            has_key,
                            self.is_refreshing,
                        ) {
                            DashboardAction::None => {}
                            DashboardAction::OpenAddPurchase => {
                                self.purchase_modal.open_fresh();
                            }
                            DashboardAction::OpenAddPurchaseForAsset(asset) => {
                                self.purchase_modal.open_for_asset(&asset);
                            }
                            DashboardAction::OpenPrefilledDcaBuy {
                                asset,
                                scheduled_date,
                                default_amount,
                            } => {
                                self.purchase_modal.open_for_dca(
                                    &asset,
                                    scheduled_date,
                                    default_amount,
                                );
                            }
                            DashboardAction::OneClickLogDca {
                                asset_id,
                                scheduled_date,
                                amount_eur,
                            } => {
                                self.is_refreshing = true;
                                self.status_banner = Some((
                                    format!(
                                        "Fetching EUR price on {} and logging DCA…",
                                        scheduled_date.format("%Y-%m-%d")
                                    ),
                                    theme::ACCENT_CYAN,
                                ));
                                self.worker.send(WorkerCommand::LogDcaOccurrence {
                                    asset_id,
                                    scheduled_date,
                                    amount_eur,
                                });
                            }
                            DashboardAction::ConfigureDca {
                                asset,
                                existing_plan,
                            } => {
                                self.dca_modal.open_for(&asset, existing_plan.as_ref());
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

        self.render_modals(ctx);
        self.render_drop_overlay(ctx);
    }
}
