use crate::infra::providers::coingecko::CoinGeckoClient;
use crate::infra::providers::composite::{
    CompositeIsinResolver, CompositeMarketDataProvider,
};
use crate::infra::providers::eulerpool::EulerpoolClient;
use crate::infra::providers::openfigi::OpenFigiClient;
use crate::infra::sqlite::asset_repo::SqliteAssetRepo;
use crate::infra::sqlite::db::SqliteDatabase;
use crate::infra::sqlite::dca_repo::SqliteDcaPlanRepo;
use crate::infra::sqlite::price_cache_repo::SqlitePriceCacheRepo;
use crate::infra::sqlite::settings_repo::SqliteSettingsRepo;
use crate::infra::sqlite::sync_repo::SqliteSyncStore;
use crate::infra::sqlite::transaction_repo::SqliteTransactionRepo;
use crate::ports::repository::{AppSettings, RepoError, SettingsRepository};
use crate::services::portfolio_service::PortfolioService;
use crate::sync::secret_cipher::SecretCipher;
use std::path::Path;
use std::sync::Arc;

/// Shared SQLite runtime exposing both `PortfolioService` and `SqliteSyncStore`
/// backed by the same underlying `SqliteDatabase` handle.
pub struct SqliteRuntime {
    pub portfolio: Arc<PortfolioService>,
    pub sync_store: SqliteSyncStore,
}

/// Opens the SQLite database at `db_path` and wires both `PortfolioService` and `SqliteSyncStore`.
pub fn open_sqlite_runtime(db_path: &Path) -> Result<SqliteRuntime, RepoError> {
    let db = SqliteDatabase::open(db_path)?;
    Ok(build_sqlite_runtime(db))
}

/// Opens the SQLite database at `db_path` with an AES-256-GCM envelope key (32 bytes)
/// used to seal `sync_identity.key_pkcs8_der` and optional market-data API keys at rest.
pub fn open_sqlite_runtime_with_secret_key(
    db_path: &Path,
    secret_key: &[u8],
) -> Result<SqliteRuntime, RepoError> {
    let cipher = Arc::new(SecretCipher::from_bytes(secret_key)?);
    let db = SqliteDatabase::open_with_secret_cipher(db_path, Some(cipher))?;
    // Fail-closed eagerly if existing settings contain secrets sealed with a different key.
    let settings_repo = SqliteSettingsRepo::new(db.clone());
    let _ = settings_repo.load_settings()?;
    Ok(build_sqlite_runtime(db))
}

/// Wires both `PortfolioService` and `SqliteSyncStore` over an already-opened `SqliteDatabase`.
pub fn build_sqlite_runtime(db: SqliteDatabase) -> SqliteRuntime {
    let sync_store = SqliteSyncStore::new(db.clone());
    let portfolio = build_sqlite_portfolio_service(db);
    SqliteRuntime {
        portfolio,
        sync_store,
    }
}

/// Opens the SQLite database at `db_path` and wires the full `PortfolioService`
/// with SQLite repositories and live market-data providers.
pub fn open_sqlite_portfolio_service(db_path: &Path) -> Result<Arc<PortfolioService>, RepoError> {
    Ok(open_sqlite_runtime(db_path)?.portfolio)
}

/// Wires a `PortfolioService` over an already-opened `SqliteDatabase`
/// (useful for both production callers and in-memory integration tests).
pub fn build_sqlite_portfolio_service(db: SqliteDatabase) -> Arc<PortfolioService> {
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
    let on_settings_updated = Arc::new(move |s: &AppSettings| {
        market_for_cb.update_api_keys(s.eulerpool_api_key.clone(), s.coingecko_api_key.clone());
    });

    Arc::new(PortfolioService::new(
        asset_repo,
        tx_repo,
        cache_repo,
        dca_repo,
        settings_repo,
        market_provider,
        isin_resolver,
        Some(on_settings_updated),
    ))
}
