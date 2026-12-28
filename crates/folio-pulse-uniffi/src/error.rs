use folio_pulse_core::ports::market_data::ProviderError;
use folio_pulse_core::ports::repository::RepoError;
use folio_pulse_core::services::portfolio_service::ServiceError;
use folio_pulse_core::sync::SyncError;
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Error, uniffi::Error)]
pub enum FolioPulseError {
    #[error("storage error: {message}")]
    Storage { message: String },

    #[error("validation error: {message}")]
    Validation { message: String },

    #[error("not found: {message}")]
    NotFound { message: String },

    #[error("market data error: {message}")]
    MarketData { message: String },

    #[error("LAN-only policy rejected {ip}: {reason}")]
    LanPolicy { ip: String, reason: String },

    #[error("pairing error: {message}")]
    Pairing { message: String },

    #[error("unauthorized peer: {message}")]
    UnauthorizedPeer { message: String },

    #[error("sync error: {message}")]
    Sync { message: String },

    #[error("internal error: {message}")]
    Internal { message: String },
}

impl From<RepoError> for FolioPulseError {
    fn from(err: RepoError) -> Self {
        Self::Storage {
            message: err.to_string(),
        }
    }
}

impl From<ProviderError> for FolioPulseError {
    fn from(err: ProviderError) -> Self {
        Self::MarketData {
            message: err.to_string(),
        }
    }
}

impl From<ServiceError> for FolioPulseError {
    fn from(err: ServiceError) -> Self {
        match err {
            ServiceError::Repo(e) => Self::from(e),
            ServiceError::Provider(e) => Self::from(e),
            ServiceError::Validation(message) => Self::Validation { message },
        }
    }
}

impl From<SyncError> for FolioPulseError {
    fn from(err: SyncError) -> Self {
        match err {
            SyncError::NonLanAddress { ip, reason } => Self::LanPolicy { ip, reason },
            SyncError::Pairing(message) => Self::Pairing { message },
            SyncError::UnauthorizedPeer(message) => Self::UnauthorizedPeer { message },
            SyncError::InvalidPayload(message) => Self::Validation { message },
            SyncError::Repo(e) => Self::from(e),
            other => Self::Sync {
                message: other.to_string(),
            },
        }
    }
}
