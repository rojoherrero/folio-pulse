use crate::domain::asset::Asset;
use crate::domain::dca::DcaPlan;
use crate::domain::quote::{PricePoint, Quote};
use crate::domain::transaction::{NewTransaction, Transaction};
use std::collections::HashMap;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum RepoError {
    #[error("database error: {0}")]
    Storage(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppSettings {
    pub eulerpool_api_key: String,
    pub coingecko_api_key: String,
    pub cache_ttl_minutes: u64,
    pub lan_sync_enabled: bool,
    pub lan_sync_port: u16,
    pub lan_sync_bind_ip: String,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            eulerpool_api_key: String::new(),
            coingecko_api_key: String::new(),
            cache_ttl_minutes: 180,
            lan_sync_enabled: true,
            lan_sync_port: crate::sync::DEFAULT_SYNC_PORT,
            lan_sync_bind_ip: String::new(),
        }
    }
}

pub trait AssetRepository: Send + Sync {
    fn list_assets(&self) -> Result<Vec<Asset>, RepoError>;
    fn get_asset(&self, id: &str) -> Result<Option<Asset>, RepoError>;
    fn upsert_asset(&self, asset: &Asset) -> Result<(), RepoError>;
    fn delete_asset(&self, id: &str) -> Result<(), RepoError>;
}

pub trait TransactionRepository: Send + Sync {
    fn list_transactions(&self) -> Result<Vec<Transaction>, RepoError>;
    fn insert_transaction(&self, tx: &NewTransaction) -> Result<Transaction, RepoError>;
    fn delete_transaction(&self, id: i64) -> Result<(), RepoError>;
}

pub trait PriceCacheRepository: Send + Sync {
    fn get_all_quotes(&self) -> Result<HashMap<String, Quote>, RepoError>;
    fn get_quote(&self, asset_id: &str) -> Result<Option<Quote>, RepoError>;
    fn upsert_quote(&self, quote: &Quote) -> Result<(), RepoError>;

    fn get_all_histories(&self) -> Result<HashMap<String, Vec<PricePoint>>, RepoError>;
    fn get_history(&self, asset_id: &str) -> Result<Vec<PricePoint>, RepoError>;
    fn upsert_history(&self, asset_id: &str, points: &[PricePoint]) -> Result<(), RepoError>;
}

pub trait SettingsRepository: Send + Sync {
    fn load_settings(&self) -> Result<AppSettings, RepoError>;
    fn save_settings(&self, settings: &AppSettings) -> Result<(), RepoError>;
}

pub trait DcaPlanRepository: Send + Sync {
    fn list_dca_plans(&self) -> Result<Vec<DcaPlan>, RepoError>;
    fn upsert_dca_plan(&self, plan: &DcaPlan) -> Result<(), RepoError>;
    fn delete_dca_plan(&self, asset_id: &str) -> Result<(), RepoError>;
}
