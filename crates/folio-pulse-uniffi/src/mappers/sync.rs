use crate::dto::{
    FfiApplyCounts, FfiPairOutcome, FfiPeerInfo, FfiSyncReport, FfiSyncServerEvent,
};
use folio_pulse_core::infra::sqlite::sync_repo::SyncPeerRecord;
use folio_pulse_core::sync::protocol::ApplyCounts;
use folio_pulse_core::sync::transport::{PairOutcome, SyncReport, SyncServerEvent};

pub fn to_ffi_peer(peer: &SyncPeerRecord, pending_push_count: u64) -> FfiPeerInfo {
    FfiPeerInfo {
        peer_device_id: peer.peer_device_id.clone(),
        peer_name: peer.peer_name.clone(),
        cert_sha256: peer.cert_sha256.clone(),
        paired_at_rfc3339: peer.paired_at.clone(),
        last_sync_at_rfc3339: peer.last_sync_at.clone(),
        last_known_ip: peer.last_known_ip.clone(),
        last_known_port: peer.last_known_port,
        revoked: peer.revoked,
        pending_push_count,
    }
}

pub fn to_ffi_pair_outcome(outcome: PairOutcome) -> FfiPairOutcome {
    FfiPairOutcome {
        peer_device_id: outcome.peer_device_id,
        peer_name: outcome.peer_name,
        imported_api_keys: outcome.imported_api_keys,
    }
}

pub fn to_ffi_apply_counts(counts: ApplyCounts) -> FfiApplyCounts {
    let total_applied = counts.total_applied();
    FfiApplyCounts {
        inserted: counts.inserted,
        updated: counts.updated,
        tombstoned: counts.tombstoned,
        ignored: counts.ignored,
        resurrected_assets: counts.resurrected_assets,
        quotes_updated: counts.quotes_updated,
        history_updated: counts.history_updated,
        total_applied,
    }
}

pub fn to_ffi_sync_report(report: SyncReport) -> FfiSyncReport {
    FfiSyncReport {
        peer_device_id: report.peer_device_id,
        peer_name: report.peer_name,
        pushed: to_ffi_apply_counts(report.pushed),
        pulled: to_ffi_apply_counts(report.pulled),
    }
}

pub fn to_ffi_sync_server_event(event: SyncServerEvent) -> FfiSyncServerEvent {
    match event {
        SyncServerEvent::PeerPaired {
            peer_device_id,
            peer_name,
            peer_ip,
            shared_api_keys,
        } => FfiSyncServerEvent::PeerPaired {
            peer_device_id,
            peer_name,
            peer_ip,
            shared_api_keys,
        },
        SyncServerEvent::SyncCompleted(report) => FfiSyncServerEvent::SyncCompleted {
            report: to_ffi_sync_report(report),
        },
        SyncServerEvent::ConnectionRejected { peer_ip, reason } => {
            FfiSyncServerEvent::ConnectionRejected { peer_ip, reason }
        }
    }
}
