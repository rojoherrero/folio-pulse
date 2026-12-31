pub mod cert;
pub mod hlc;
pub mod lan_guard;
pub mod merge;
pub mod pairing;
pub mod protocol;
pub mod secret_cipher;
pub mod tls;
pub mod transport;

use crate::ports::repository::RepoError;
use thiserror::Error;

pub const PROTOCOL_VERSION: u16 = 1;
pub const DEFAULT_SYNC_PORT: u16 = 47832;

#[derive(Debug, Error)]
pub enum SyncError {
    #[error("LAN-only policy rejected address {ip}: {reason}")]
    NonLanAddress { ip: String, reason: String },

    #[error("invalid sync URI or payload: {0}")]
    InvalidPayload(String),

    #[error("invalid HLC timestamp: {0}")]
    InvalidHlc(String),

    #[error("clock skew exceeds limit ({drift_ms} ms)")]
    ClockSkewTooLarge { drift_ms: i64 },

    #[error("TLS / identity error: {0}")]
    Tls(String),

    #[error("pairing failed: {0}")]
    Pairing(String),

    #[error("peer not authorized or revoked: {0}")]
    UnauthorizedPeer(String),

    #[error("protocol mismatch or framing error: {0}")]
    Protocol(String),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error(transparent)]
    Repo(#[from] RepoError),
}
