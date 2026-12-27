pub mod client;
pub mod server;
mod server_handlers;

use crate::infra::sqlite::sync_repo::SqliteSyncStore;
use crate::sync::SyncError;
use crate::sync::protocol::{ApplyCounts, SyncFrame, read_frame, write_frame};
use std::io::{Read, Write};
use std::sync::Arc;
use std::time::Duration;

pub const DEFAULT_IO_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairOutcome {
    pub peer_device_id: String,
    pub peer_name: String,
    pub imported_api_keys: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncReport {
    pub peer_device_id: String,
    pub peer_name: String,
    pub pushed: ApplyCounts,
    pub pulled: ApplyCounts,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncServerEvent {
    PeerPaired {
        peer_device_id: String,
        peer_name: String,
        peer_ip: String,
        shared_api_keys: bool,
    },
    SyncCompleted(SyncReport),
    ConnectionRejected {
        peer_ip: String,
        reason: String,
    },
}

pub type SyncEventCallback = Arc<dyn Fn(SyncServerEvent) + Send + Sync>;

pub(crate) fn send_delta_batches<S: Read + Write>(
    stream: &mut S,
    store: &SqliteSyncStore,
    since_hlc: &str,
    since_price_fetched_at: Option<&str>,
) -> Result<(ApplyCounts, String), SyncError> {
    let batches = store.extract_delta_batches(since_hlc, since_price_fetched_at)?;
    let mut pushed_counts = ApplyCounts::default();
    let mut highest_pushed_hlc = since_hlc.to_string();

    for batch in batches {
        let expected_seq = batch.batch_seq;
        let batch_max = batch.max_hlc_in_batch.clone();
        write_frame(stream, &SyncFrame::DeltaBatch(batch))?;

        match read_frame(stream)? {
            SyncFrame::DeltaAck {
                batch_seq,
                applied_hlc,
                counts,
            } => {
                if batch_seq != expected_seq {
                    return Err(SyncError::Protocol(format!(
                        "unexpected ack seq {batch_seq}, expected {expected_seq}"
                    )));
                }
                pushed_counts.add_assign(&counts);
                if batch_max.as_str() > highest_pushed_hlc.as_str() {
                    highest_pushed_hlc = batch_max;
                }
                if applied_hlc.as_str() > highest_pushed_hlc.as_str() {
                    highest_pushed_hlc = applied_hlc;
                }
            }
            SyncFrame::Error { message, .. } => {
                return Err(SyncError::Protocol(format!("peer rejected batch: {message}")));
            }
            other => {
                return Err(SyncError::Protocol(format!(
                    "expected DeltaAck, received {other:?}"
                )));
            }
        }
    }

    Ok((pushed_counts, highest_pushed_hlc))
}

pub(crate) fn receive_delta_batches<S: Read + Write>(
    stream: &mut S,
    store: &SqliteSyncStore,
) -> Result<(ApplyCounts, String, Option<String>), SyncError> {
    let mut pulled_counts = ApplyCounts::default();
    let mut highest_pulled_hlc = String::new();
    let mut highest_price_fetched_at: Option<String> = None;

    loop {
        match read_frame(stream)? {
            SyncFrame::DeltaBatch(batch) => {
                let seq = batch.batch_seq;
                let is_final = batch.is_final;
                let batch_max = batch.max_hlc_in_batch.clone();
                let batch_max_price = batch.max_price_fetched_at.clone();

                if !batch_max.is_empty() {
                    store.advance_hlc_from_remote(&batch_max)?;
                }
                let counts = store.apply_delta_batch(&batch)?;
                pulled_counts.add_assign(&counts);

                if batch_max.as_str() > highest_pulled_hlc.as_str() {
                    highest_pulled_hlc = batch_max.clone();
                }
                if let Some(p) = batch_max_price
                    && highest_price_fetched_at
                        .as_deref()
                        .is_none_or(|cur| p.as_str() > cur)
                {
                    highest_price_fetched_at = Some(p);
                }

                write_frame(
                    stream,
                    &SyncFrame::DeltaAck {
                        batch_seq: seq,
                        applied_hlc: batch_max,
                        counts,
                    },
                )?;

                if is_final {
                    break;
                }
            }
            SyncFrame::Error { message, .. } => {
                return Err(SyncError::Protocol(format!("peer error: {message}")));
            }
            other => {
                return Err(SyncError::Protocol(format!(
                    "expected DeltaBatch, received {other:?}"
                )));
            }
        }
    }

    Ok((pulled_counts, highest_pulled_hlc, highest_price_fetched_at))
}
