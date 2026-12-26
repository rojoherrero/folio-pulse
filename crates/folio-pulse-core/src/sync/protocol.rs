use crate::sync::SyncError;
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};

/// Hard cap on a single sync wire frame payload (4 MiB).
pub const MAX_FRAME_BYTES: usize = 4 * 1024 * 1024;
/// Maximum number of records packed into a single `DeltaBatch` frame.
pub const DEFAULT_BATCH_LIMIT: usize = 200;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SyncAsset {
    pub id: String,
    pub name: String,
    pub isin: Option<String>,
    pub ticker: String,
    pub exchange: String,
    pub coingecko_id: Option<String>,
    pub asset_type: String,
    pub category: String,
    pub ter_pct: Option<f64>,
    pub updated_hlc: String,
    pub deleted_hlc: Option<String>,
    pub origin_device_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SyncTransaction {
    pub sync_id: String,
    pub asset_id: String,
    pub kind: String,
    pub date: String,
    pub quantity: f64,
    pub unit_price_eur: f64,
    pub fee_eur: f64,
    pub notes: String,
    pub updated_hlc: String,
    pub deleted_hlc: Option<String>,
    pub origin_device_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SyncDcaPlan {
    pub asset_id: String,
    pub enabled: bool,
    pub frequency: String,
    pub day_of_month: u8,
    pub weekday: u8,
    pub anchor_date: String,
    pub amount_eur: Option<f64>,
    pub roll_to_next_business_day: bool,
    pub updated_hlc: String,
    pub deleted_hlc: Option<String>,
    pub origin_device_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SyncPricePoint {
    pub asset_id: String,
    pub date: String,
    pub price_eur: f64,
    pub fetched_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SyncQuote {
    pub asset_id: String,
    pub price_eur: f64,
    pub prev_close_eur: Option<f64>,
    pub change_24h_pct: Option<f64>,
    pub fetched_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OptionalApiKeys {
    pub eulerpool_api_key: String,
    pub coingecko_api_key: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApplyCounts {
    pub inserted: u64,
    pub updated: u64,
    pub tombstoned: u64,
    pub ignored: u64,
    pub resurrected_assets: u64,
    pub quotes_updated: u64,
    pub history_updated: u64,
}

impl ApplyCounts {
    pub fn add_assign(&mut self, other: &ApplyCounts) {
        self.inserted += other.inserted;
        self.updated += other.updated;
        self.tombstoned += other.tombstoned;
        self.ignored += other.ignored;
        self.resurrected_assets += other.resurrected_assets;
        self.quotes_updated += other.quotes_updated;
        self.history_updated += other.history_updated;
    }

    pub fn total_applied(&self) -> u64 {
        self.inserted
            + self.updated
            + self.tombstoned
            + self.resurrected_assets
            + self.quotes_updated
            + self.history_updated
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DeltaBatchPayload {
    pub batch_seq: u32,
    pub is_final: bool,
    pub max_hlc_in_batch: String,
    pub max_price_fetched_at: Option<String>,
    pub assets: Vec<SyncAsset>,
    pub transactions: Vec<SyncTransaction>,
    pub dca_plans: Vec<SyncDcaPlan>,
    pub price_history: Vec<SyncPricePoint>,
    pub quote_cache: Vec<SyncQuote>,
}

impl DeltaBatchPayload {
    pub fn record_count(&self) -> usize {
        self.assets.len()
            + self.transactions.len()
            + self.dca_plans.len()
            + self.price_history.len()
            + self.quote_cache.len()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncErrorCode {
    VersionMismatch,
    AuthFailed,
    InvalidPairingToken,
    ClockSkewTooLarge,
    StorageError,
    ProtocolError,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SyncFrame {
    Hello {
        protocol_version: u16,
        device_id: String,
        device_name: String,
        known_remote_hlc: String,
        known_remote_price_fetched_at: Option<String>,
        local_max_hlc: String,
    },
    HelloAck {
        protocol_version: u16,
        device_id: String,
        device_name: String,
        known_remote_hlc: String,
        known_remote_price_fetched_at: Option<String>,
        local_max_hlc: String,
    },
    PairRequest {
        protocol_version: u16,
        pairing_token: String,
        device_id: String,
        device_name: String,
        cert_sha256: String,
    },
    PairResponse {
        protocol_version: u16,
        device_id: String,
        device_name: String,
        cert_sha256: String,
        optional_api_keys: Option<OptionalApiKeys>,
    },
    DeltaBatch(DeltaBatchPayload),
    DeltaAck {
        batch_seq: u32,
        applied_hlc: String,
        counts: ApplyCounts,
    },
    SyncComplete,
    Error {
        code: SyncErrorCode,
        message: String,
    },
}

/// Writes a single length-prefixed UTF-8 JSON sync frame (`[u32 BE len][payload]`).
pub fn write_frame<W: Write>(writer: &mut W, frame: &SyncFrame) -> Result<(), SyncError> {
    let payload = serde_json::to_vec(frame)
        .map_err(|e| SyncError::Protocol(format!("serialize sync frame: {e}")))?;
    if payload.len() > MAX_FRAME_BYTES {
        return Err(SyncError::Protocol(format!(
            "outbound frame size {} exceeds max {} bytes",
            payload.len(),
            MAX_FRAME_BYTES
        )));
    }
    let len_be = (payload.len() as u32).to_be_bytes();
    writer.write_all(&len_be)?;
    writer.write_all(&payload)?;
    writer.flush()?;
    Ok(())
}

/// Reads a single length-prefixed UTF-8 JSON sync frame.
pub fn read_frame<R: Read>(reader: &mut R) -> Result<SyncFrame, SyncError> {
    let mut len_buf = [0u8; 4];
    reader.read_exact(&mut len_buf)?;
    let len = u32::from_be_bytes(len_buf) as usize;
    if len == 0 || len > MAX_FRAME_BYTES {
        return Err(SyncError::Protocol(format!(
            "invalid incoming frame length {len}"
        )));
    }
    let mut payload = vec![0u8; len];
    reader.read_exact(&mut payload)?;
    serde_json::from_slice(&payload)
        .map_err(|e| SyncError::Protocol(format!("deserialize sync frame: {e}")))
}
