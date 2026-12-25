use crate::domain::asset::{Asset, CryptoCandidate, IsinResolution};
use crate::domain::dca::DcaPlan;
use crate::domain::quote::PricePoint;
use crate::domain::transaction::NewTransaction;
use crate::ports::repository::AppSettings;
use crate::services::portfolio_service::{
    DashboardData, PortfolioService, RecordTransactionRequest,
};
use chrono::NaiveDate;
use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;

#[derive(Debug)]
pub enum WorkerCommand {
    LoadDashboard,
    RefreshMarketData { force: bool },
    ResolveIsin(String),
    SearchCrypto(String),
    LookupHistoricalPrice { asset: Asset, date: NaiveDate },
    RecordTransaction(RecordTransactionRequest),
    DeleteTransaction(i64),
    UpdateAsset(Asset),
    SaveSettings(AppSettings),
    SaveDcaPlan(DcaPlan),
    DeleteDcaPlan(String),
    LogDcaOccurrence {
        asset_id: String,
        scheduled_date: NaiveDate,
        amount_eur: f64,
    },
    ResolveCsvAssets(Vec<String>),
    ImportCsvTransactions {
        assets: Vec<Asset>,
        transactions: Vec<NewTransaction>,
    },
}

#[derive(Debug)]
pub enum WorkerEvent {
    DashboardLoaded(DashboardData),
    RefreshFinished {
        data: DashboardData,
        refreshed_count: usize,
        skipped_cached_count: usize,
        warnings: Vec<String>,
    },
    IsinResolved(Result<IsinResolution, String>),
    CryptoSearched(Result<Vec<CryptoCandidate>, String>),
    HistoricalPriceFound {
        asset_id: String,
        requested_date: NaiveDate,
        result: Result<PricePoint, String>,
    },
    TransactionSaved {
        data: DashboardData,
        message: String,
    },
    CsvAssetsResolved(HashMap<String, Asset>),
    CsvImported {
        data: DashboardData,
        imported_count: usize,
        new_assets_count: usize,
    },
    SettingsSaved(AppSettings),
    Error(String),
}

pub struct WorkerHandle {
    tx: Sender<WorkerCommand>,
    rx: Receiver<WorkerEvent>,
    repaint_ctx: Arc<Mutex<Option<egui::Context>>>,
}

impl WorkerHandle {
    pub fn spawn(service: Arc<PortfolioService>) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel::<WorkerCommand>();
        let (evt_tx, evt_rx) = mpsc::channel::<WorkerEvent>();
        let repaint_ctx: Arc<Mutex<Option<egui::Context>>> = Arc::new(Mutex::new(None));
        let repaint_clone = repaint_ctx.clone();

        thread::spawn(move || {
            while let Ok(cmd) = cmd_rx.recv() {
                let event = handle_command(&service, cmd);
                if evt_tx.send(event).is_err() {
                    break;
                }
                if let Ok(guard) = repaint_clone.lock()
                    && let Some(ctx) = guard.as_ref()
                {
                    ctx.request_repaint();
                }
            }
        });

        Self {
            tx: cmd_tx,
            rx: evt_rx,
            repaint_ctx,
        }
    }

    pub fn bind_egui_context(&self, ctx: egui::Context) {
        if let Ok(mut guard) = self.repaint_ctx.lock() {
            *guard = Some(ctx);
        }
    }

    pub fn send(&self, cmd: WorkerCommand) {
        let _ = self.tx.send(cmd);
    }

    pub fn poll_events(&self) -> Vec<WorkerEvent> {
        let mut events = Vec::new();
        while let Ok(evt) = self.rx.try_recv() {
            events.push(evt);
        }
        events
    }
}

fn handle_command(service: &PortfolioService, cmd: WorkerCommand) -> WorkerEvent {
    match cmd {
        WorkerCommand::LoadDashboard => match service.load_dashboard() {
            Ok(data) => WorkerEvent::DashboardLoaded(data),
            Err(e) => WorkerEvent::Error(e.to_string()),
        },
        WorkerCommand::RefreshMarketData { force } => match service.refresh_market_data(force) {
            Ok(report) => WorkerEvent::RefreshFinished {
                data: report.data,
                refreshed_count: report.refreshed_count,
                skipped_cached_count: report.skipped_cached_count,
                warnings: report.warnings,
            },
            Err(e) => WorkerEvent::Error(e.to_string()),
        },
        WorkerCommand::ResolveIsin(isin) => {
            WorkerEvent::IsinResolved(service.resolve_isin(&isin).map_err(|e| e.to_string()))
        }
        WorkerCommand::SearchCrypto(query) => {
            WorkerEvent::CryptoSearched(service.search_crypto(&query).map_err(|e| e.to_string()))
        }
        WorkerCommand::LookupHistoricalPrice { asset, date } => {
            let asset_id = asset.id.clone();
            let result = service
                .lookup_price_on_date(&asset, date)
                .map_err(|e| e.to_string());
            WorkerEvent::HistoricalPriceFound {
                asset_id,
                requested_date: date,
                result,
            }
        }
        WorkerCommand::RecordTransaction(req) => match service.record_transaction(req) {
            Ok(data) => WorkerEvent::TransactionSaved {
                data,
                message: "Transaction saved to SQLite.".into(),
            },
            Err(e) => WorkerEvent::Error(e.to_string()),
        },
        WorkerCommand::DeleteTransaction(id) => match service.delete_transaction(id) {
            Ok(data) => WorkerEvent::TransactionSaved {
                data,
                message: "Transaction deleted.".into(),
            },
            Err(e) => WorkerEvent::Error(e.to_string()),
        },
        WorkerCommand::UpdateAsset(asset) => match service.update_asset(asset) {
            Ok(data) => WorkerEvent::TransactionSaved {
                data,
                message: "Asset updated.".into(),
            },
            Err(e) => WorkerEvent::Error(e.to_string()),
        },
        WorkerCommand::SaveSettings(settings) => match service.save_settings(settings) {
            Ok(saved) => WorkerEvent::SettingsSaved(saved),
            Err(e) => WorkerEvent::Error(e.to_string()),
        },
        WorkerCommand::SaveDcaPlan(plan) => match service.save_dca_plan(plan) {
            Ok(data) => WorkerEvent::TransactionSaved {
                data,
                message: "DCA schedule saved.".into(),
            },
            Err(e) => WorkerEvent::Error(e.to_string()),
        },
        WorkerCommand::DeleteDcaPlan(asset_id) => match service.delete_dca_plan(&asset_id) {
            Ok(data) => WorkerEvent::TransactionSaved {
                data,
                message: "DCA schedule removed.".into(),
            },
            Err(e) => WorkerEvent::Error(e.to_string()),
        },
        WorkerCommand::LogDcaOccurrence {
            asset_id,
            scheduled_date,
            amount_eur,
        } => match service.log_dca_occurrence(&asset_id, scheduled_date, amount_eur) {
            Ok(data) => WorkerEvent::TransactionSaved {
                data,
                message: format!(
                    "Logged scheduled DCA buy for {} on {}.",
                    asset_id,
                    scheduled_date.format("%Y-%m-%d")
                ),
            },
            Err(e) => WorkerEvent::Error(e.to_string()),
        },
        WorkerCommand::ResolveCsvAssets(ids) => {
            WorkerEvent::CsvAssetsResolved(service.resolve_csv_assets(&ids))
        }
        WorkerCommand::ImportCsvTransactions {
            assets,
            transactions,
        } => match service.import_csv_transactions(assets, transactions) {
            Ok(report) => WorkerEvent::CsvImported {
                data: report.data,
                imported_count: report.imported_count,
                new_assets_count: report.new_assets_count,
            },
            Err(e) => WorkerEvent::Error(e.to_string()),
        },
    }
}
