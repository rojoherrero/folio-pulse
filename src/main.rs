use folio_pulse::infra::providers::coingecko::CoinGeckoClient;
use folio_pulse::infra::providers::composite::{
    CompositeIsinResolver, CompositeMarketDataProvider,
};
use folio_pulse::infra::providers::eulerpool::EulerpoolClient;
use folio_pulse::infra::providers::openfigi::OpenFigiClient;
use folio_pulse::infra::sqlite::asset_repo::SqliteAssetRepo;
use folio_pulse::infra::sqlite::db::{SqliteDatabase, default_db_path};
use folio_pulse::infra::sqlite::dca_repo::SqliteDcaPlanRepo;
use folio_pulse::infra::sqlite::price_cache_repo::SqlitePriceCacheRepo;
use folio_pulse::infra::sqlite::settings_repo::SqliteSettingsRepo;
use folio_pulse::infra::sqlite::transaction_repo::SqliteTransactionRepo;
use folio_pulse::ports::repository::SettingsRepository;
use folio_pulse::services::portfolio_service::PortfolioService;
use folio_pulse::services::worker::WorkerHandle;
use folio_pulse::ui::app::FolioPulseApp;
use std::sync::Arc;

fn main() -> eframe::Result<()> {
    let db_path = default_db_path();
    let db = SqliteDatabase::open(&db_path).expect("failed to initialize SQLite database");

    let asset_repo = Arc::new(SqliteAssetRepo::new(db.clone()));
    let tx_repo = Arc::new(SqliteTransactionRepo::new(db.clone()));
    let cache_repo = Arc::new(SqlitePriceCacheRepo::new(db.clone()));
    let dca_repo = Arc::new(SqliteDcaPlanRepo::new(db.clone()));
    let settings_repo = Arc::new(SqliteSettingsRepo::new(db));

    let initial_settings = settings_repo.load_settings().unwrap_or_default();

    let eulerpool = EulerpoolClient::new(initial_settings.eulerpool_api_key.clone());
    let coingecko = CoinGeckoClient::new(initial_settings.coingecko_api_key.clone());
    let openfigi = OpenFigiClient::new();

    let isin_resolver = Arc::new(CompositeIsinResolver::new(openfigi, eulerpool.clone()));
    let market_provider = Arc::new(CompositeMarketDataProvider::new(eulerpool, coingecko));

    let market_for_cb = market_provider.clone();
    let on_settings_updated = Arc::new(move |s: &folio_pulse::ports::repository::AppSettings| {
        market_for_cb.update_api_keys(s.eulerpool_api_key.clone(), s.coingecko_api_key.clone());
    });

    let service = Arc::new(PortfolioService::new(
        asset_repo,
        tx_repo,
        cache_repo,
        dca_repo,
        settings_repo,
        market_provider.clone(),
        isin_resolver,
        market_provider,
        Some(on_settings_updated),
    ));

    let worker = WorkerHandle::spawn(service);

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Folio Pulse — EUR Portfolio Tracker")
            .with_inner_size([1240.0, 820.0])
            .with_min_inner_size([920.0, 620.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Folio Pulse",
        options,
        Box::new(move |cc| Ok(Box::new(FolioPulseApp::new(cc, worker, db_path)))),
    )
}
