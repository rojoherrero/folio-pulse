use folio_pulse_core::ports::market_data::ProviderError;
use folio_pulse_core::ports::repository::RepoError;
use folio_pulse_core::services::portfolio_service::ServiceError;
use folio_pulse_core::sync::SyncError;
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Error, uniffi::Error)]
pub enum FolioPulseError {
    #[error("storage error: {detail}")]
    Storage { detail: String },

    #[error("validation error: {detail}")]
    Validation { detail: String },

    #[error("not found: {detail}")]
    NotFound { detail: String },

    #[error("market data error: {detail}")]
    MarketData { detail: String },

    #[error("LAN-only policy rejected {ip}: {reason}")]
    LanPolicy { ip: String, reason: String },

    #[error("pairing error: {detail}")]
    Pairing { detail: String },

    #[error("unauthorized peer: {detail}")]
    UnauthorizedPeer { detail: String },

    #[error("sync error: {detail}")]
    Sync { detail: String },

    #[error("internal error: {detail}")]
    Internal { detail: String },
}

impl From<RepoError> for FolioPulseError {
    fn from(err: RepoError) -> Self {
        Self::Storage {
            detail: err.to_string(),
        }
    }
}

impl From<ProviderError> for FolioPulseError {
    fn from(err: ProviderError) -> Self {
        Self::MarketData {
            detail: err.to_string(),
        }
    }
}

impl From<ServiceError> for FolioPulseError {
    fn from(err: ServiceError) -> Self {
        match err {
            ServiceError::Repo(e) => Self::from(e),
            ServiceError::Provider(e) => Self::from(e),
            ServiceError::Validation(detail) => Self::Validation { detail },
        }
    }
}

impl From<SyncError> for FolioPulseError {
    fn from(err: SyncError) -> Self {
        match err {
            SyncError::NonLanAddress { ip, reason } => Self::LanPolicy { ip, reason },
            SyncError::Pairing(detail) => Self::Pairing { detail },
            SyncError::UnauthorizedPeer(detail) => Self::UnauthorizedPeer { detail },
            SyncError::InvalidPayload(detail) => Self::Validation { detail },
            SyncError::Repo(e) => Self::from(e),
            other => Self::Sync {
                detail: other.to_string(),
            },
        }
    }
}
