pub mod dto;
pub mod error;
pub mod mappers;
pub mod portfolio_ffi;
pub mod sync_ffi;

use crate::dto::{
    FfiAllocationMode, FfiAppSettings, FfiDashboardSnapshot, FfiLanListenerInfo, FfiPairOutcome,
    FfiPricePoint, FfiRecordPurchaseInput, FfiRefreshReport, FfiSyncEventListener, FfiSyncReport,
    FfiSyncStatus, FfiTimeframe, FfiTransaction,
};
use crate::error::FolioPulseError;
use crate::portfolio_ffi::PortfolioBridge;
use crate::sync_ffi::SyncBridge;
use folio_pulse_core::bootstrap::{
    SqliteRuntime, open_sqlite_runtime, open_sqlite_runtime_with_secret_key,
};
use folio_pulse_core::infra::sqlite::sync_repo::SqliteSyncStore;
use folio_pulse_core::services::portfolio_service::PortfolioService;
use folio_pulse_core::sync::lan_guard::LanPolicy;
use folio_pulse_core::sync::secret_cipher::SECRET_KEY_LEN;
use std::fs;
use std::path::Path;
use std::sync::Arc;

uniffi::setup_scaffolding!();

/// Coarse-grained FFI facade over `folio-pulse-core` for mobile platforms (Android / Kotlin).
///
/// All production instances constructed via [`FolioPulseCore::open`] hard-enforce
/// [`LanPolicy::StrictLanOnly`], preventing LAN sync sockets from ever contacting
/// public/WAN IP addresses or performing DNS resolution.
#[derive(uniffi::Object)]
pub struct FolioPulseCore {
    portfolio: PortfolioBridge,
    sync: SyncBridge,
}

#[uniffi::export]
impl FolioPulseCore {
    /// Opens the local SQLite database at `db_path`, prepares `key_storage_dir`,
    /// runs additive schema migrations, initializes the persistent Ed25519 device
    /// identity, and wires market-data providers.
    #[uniffi::constructor]
    pub fn open(db_path: String, key_storage_dir: String) -> Result<Arc<Self>, FolioPulseError> {
        Self::open_internal(
            Path::new(&db_path),
            Path::new(&key_storage_dir),
            None,
            LanPolicy::StrictLanOnly,
        )
    }

    /// Opens the local SQLite database using a 32-byte envelope encryption key
    /// (typically unsealed from Android KeyStore) so the Ed25519 device private key
    /// and optional market-data API keys are sealed with AES-256-GCM at rest.
    #[uniffi::constructor]
    pub fn open_with_secret_key(
        db_path: String,
        key_storage_dir: String,
        secret_key: Vec<u8>,
    ) -> Result<Arc<Self>, FolioPulseError> {
        if secret_key.len() != SECRET_KEY_LEN {
            return Err(FolioPulseError::Validation {
                detail: format!(
                    "secret_key must be exactly {SECRET_KEY_LEN} bytes (got {})",
                    secret_key.len()
                ),
            });
        }
        Self::open_internal(
            Path::new(&db_path),
            Path::new(&key_storage_dir),
            Some(&secret_key),
            LanPolicy::StrictLanOnly,
        )
    }

    /// Returns a pre-computed dashboard snapshot ready for Compose UI.
    pub fn get_dashboard_snapshot(
        &self,
        timeframe: FfiTimeframe,
        allocation_mode: FfiAllocationMode,
    ) -> Result<FfiDashboardSnapshot, FolioPulseError> {
        self.portfolio
            .get_dashboard_snapshot(timeframe, allocation_mode)
    }

    /// Lists recorded transactions ordered chronologically, optionally filtered by `asset_id`.
    pub fn list_transactions(
        &self,
        asset_id_filter: Option<String>,
    ) -> Result<Vec<FfiTransaction>, FolioPulseError> {
        self.portfolio.list_transactions(asset_id_filter)
    }

    /// Looks up the EUR price for an existing tracked asset on `date_iso` (`YYYY-MM-DD`).
    pub fn lookup_price_on_date(
        &self,
        asset_id: String,
        date_iso: String,
    ) -> Result<FfiPricePoint, FolioPulseError> {
        self.portfolio.lookup_price_on_date(&asset_id, &date_iso)
    }

    /// Records a quick purchase (`Buy`) for an existing tracked asset (UUIDv7 + HLC)
    /// and returns the refreshed dashboard snapshot.
    pub fn record_purchase(
        &self,
        input: FfiRecordPurchaseInput,
        timeframe: FfiTimeframe,
        allocation_mode: FfiAllocationMode,
    ) -> Result<FfiDashboardSnapshot, FolioPulseError> {
        self.portfolio
            .record_purchase(input, timeframe, allocation_mode)
    }

    /// 1-click DCA execution: records a Buy for `amount_eur` on `effective_date_iso`
    /// and returns the updated dashboard snapshot.
    pub fn log_dca_occurrence(
        &self,
        asset_id: String,
        effective_date_iso: String,
        amount_eur: f64,
        timeframe: FfiTimeframe,
        allocation_mode: FfiAllocationMode,
    ) -> Result<FfiDashboardSnapshot, FolioPulseError> {
        self.portfolio.log_dca_occurrence(
            &asset_id,
            &effective_date_iso,
            amount_eur,
            timeframe,
            allocation_mode,
        )
    }

    /// Refreshes live EUR quotes and historical curves via market-data providers.
    pub fn refresh_market_data(
        &self,
        force: bool,
        timeframe: FfiTimeframe,
        allocation_mode: FfiAllocationMode,
    ) -> Result<FfiRefreshReport, FolioPulseError> {
        self.portfolio
            .refresh_market_data(force, timeframe, allocation_mode)
    }

    /// Persists app settings (API keys, cache TTL, LAN sync preferences) and updates live providers.
    pub fn save_settings(
        &self,
        settings: FfiAppSettings,
    ) -> Result<FfiAppSettings, FolioPulseError> {
        self.portfolio.save_settings(settings)
    }

    /// Returns local device identity, active listener info, paired peers, and pending change counts.
    pub fn get_sync_status(&self) -> Result<FfiSyncStatus, FolioPulseError> {
        self.sync.get_sync_status()
    }

    /// Updates the human-readable local device name advertised during pairing and sync.
    pub fn set_device_name(&self, name: String) -> Result<FfiSyncStatus, FolioPulseError> {
        self.sync.set_device_name(&name)
    }

    /// Pairs this device with a Desktop host using its ephemeral `foliopulse://pair?...` QR URI.
    pub fn pair_with_qr_payload(
        &self,
        qr_uri: String,
        local_device_name: String,
    ) -> Result<FfiPairOutcome, FolioPulseError> {
        self.sync
            .pair_with_qr_payload(&qr_uri, &local_device_name, self.portfolio.service())
    }

    /// Executes a bidirectional mTLS 1.3 delta sync session with a paired peer on the local LAN.
    pub fn sync_with_peer(
        &self,
        peer_id: String,
        lan_host: String,
        port: u16,
    ) -> Result<FfiSyncReport, FolioPulseError> {
        self.sync.sync_with_peer(&peer_id, &lan_host, port)
    }

    /// Starts the foreground LAN mTLS 1.3 sync listener on `bind_lan_ip:port` (`port = 0` for ephemeral).
    pub fn start_lan_listener(
        &self,
        bind_lan_ip: String,
        port: u16,
        listener: Option<Box<dyn FfiSyncEventListener>>,
    ) -> Result<FfiLanListenerInfo, FolioPulseError> {
        self.sync.start_lan_listener(&bind_lan_ip, port, listener)
    }

    /// Stops the foreground LAN mTLS 1.3 sync listener if running.
    pub fn stop_lan_listener(&self) -> Result<(), FolioPulseError> {
        self.sync.stop_lan_listener()
    }

    /// Marks a paired peer as revoked so future sync handshakes from it are rejected.
    pub fn revoke_peer(&self, peer_id: String) -> Result<FfiSyncStatus, FolioPulseError> {
        self.sync.revoke_peer(&peer_id)
    }

    /// Permanently removes a peer record from local sync storage.
    pub fn delete_peer(&self, peer_id: String) -> Result<FfiSyncStatus, FolioPulseError> {
        self.sync.delete_peer(&peer_id)
    }
}

impl FolioPulseCore {
    fn open_internal(
        db_path: &Path,
        key_storage_dir: &Path,
        secret_key: Option<&[u8]>,
        policy: LanPolicy,
    ) -> Result<Arc<Self>, FolioPulseError> {
        if db_path.as_os_str().is_empty() {
            return Err(FolioPulseError::Validation {
                detail: "db_path cannot be empty".into(),
            });
        }
        if let Some(parent) = db_path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent).map_err(|e| FolioPulseError::Storage {
                detail: format!("create db directory '{}': {e}", parent.display()),
            })?;
        }
        if !key_storage_dir.as_os_str().is_empty() {
            fs::create_dir_all(key_storage_dir).map_err(|e| FolioPulseError::Storage {
                detail: format!(
                    "create key storage directory '{}': {e}",
                    key_storage_dir.display()
                ),
            })?;
        }

        let runtime = match secret_key {
            Some(key) => open_sqlite_runtime_with_secret_key(db_path, key)?,
            None => open_sqlite_runtime(db_path)?,
        };
        // Eagerly verify the persistent Ed25519 device identity exists and is readable.
        let _ = runtime.sync_store.load_identity()?;

        Ok(Arc::new(Self {
            portfolio: PortfolioBridge::new(runtime.portfolio),
            sync: SyncBridge::new(runtime.sync_store, policy),
        }))
    }

    #[doc(hidden)]
    pub fn open_with_policy_for_tests(
        db_path: &Path,
        key_storage_dir: &Path,
        policy: LanPolicy,
    ) -> Result<Arc<Self>, FolioPulseError> {
        Self::open_internal(db_path, key_storage_dir, None, policy)
    }

    #[doc(hidden)]
    pub fn from_runtime_for_tests(runtime: SqliteRuntime, policy: LanPolicy) -> Arc<Self> {
        Arc::new(Self {
            portfolio: PortfolioBridge::new(runtime.portfolio),
            sync: SyncBridge::new(runtime.sync_store, policy),
        })
    }

    #[doc(hidden)]
    pub fn sync_store_for_tests(&self) -> &SqliteSyncStore {
        self.sync.store()
    }

    #[doc(hidden)]
    pub fn portfolio_service_for_tests(&self) -> &Arc<PortfolioService> {
        self.portfolio.service()
    }
}
