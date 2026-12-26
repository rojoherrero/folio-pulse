use crate::sync::SyncError;
use ring::rand::{SecureRandom, SystemRandom};
use std::time::{SystemTime, UNIX_EPOCH};

/// Maximum tolerated forward clock drift between peers (5 minutes).
pub const MAX_CLOCK_DRIFT_MS: i64 = 5 * 60 * 1000;

/// Fixed-width, lexicographically sortable Hybrid Logical Clock timestamp:
/// `<physical_ms: 13 digits>-<logical: 4 hex digits>-<node_prefix: 8 lowercase hex chars>`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct HlcTimestamp {
    pub physical_ms: u64,
    pub logical: u16,
    pub node_prefix: String,
}

impl HlcTimestamp {
    pub fn format_canonical(&self) -> String {
        format!(
            "{:013}-{:04x}-{}",
            self.physical_ms, self.logical, self.node_prefix
        )
    }

    pub fn parse(raw: &str) -> Result<Self, SyncError> {
        let mut parts = raw.split('-');
        let phys_str = parts
            .next()
            .ok_or_else(|| SyncError::InvalidHlc(raw.to_string()))?;
        let log_str = parts
            .next()
            .ok_or_else(|| SyncError::InvalidHlc(raw.to_string()))?;
        let node_str = parts
            .next()
            .ok_or_else(|| SyncError::InvalidHlc(raw.to_string()))?;
        if parts.next().is_some()
            || phys_str.len() != 13
            || log_str.len() != 4
            || node_str.len() != 8
            || !node_str.chars().all(|c| c.is_ascii_hexdigit())
        {
            return Err(SyncError::InvalidHlc(raw.to_string()));
        }

        let physical_ms = phys_str
            .parse::<u64>()
            .map_err(|_| SyncError::InvalidHlc(raw.to_string()))?;
        let logical = u16::from_str_radix(log_str, 16)
            .map_err(|_| SyncError::InvalidHlc(raw.to_string()))?;

        Ok(Self {
            physical_ms,
            logical,
            node_prefix: node_str.to_ascii_lowercase(),
        })
    }
}

/// Extracts a deterministic 8-hex-char node prefix from a device UUID string.
pub fn device_node_prefix(device_id: &str) -> String {
    let hex_only: String = device_id
        .chars()
        .filter(|c| c.is_ascii_hexdigit())
        .take(8)
        .collect::<String>()
        .to_ascii_lowercase();
    if hex_only.len() == 8 {
        hex_only
    } else {
        format!("{hex_only:0<8}")
    }
}

/// Returns current UNIX epoch time in milliseconds.
pub fn current_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Advances the local HLC by one local event given the previous HLC string (if any).
pub fn tick_hlc(last_hlc: &str, device_id: &str, now_ms: u64) -> Result<String, SyncError> {
    let node_prefix = device_node_prefix(device_id);
    if last_hlc.is_empty() {
        return Ok(HlcTimestamp {
            physical_ms: now_ms,
            logical: 0,
            node_prefix,
        }
        .format_canonical());
    }

    let prev = HlcTimestamp::parse(last_hlc)?;
    let (physical_ms, logical) = if now_ms > prev.physical_ms {
        (now_ms, 0)
    } else if prev.logical == u16::MAX {
        (prev.physical_ms.saturating_add(1), 0)
    } else {
        (prev.physical_ms, prev.logical + 1)
    };

    Ok(HlcTimestamp {
        physical_ms,
        logical,
        node_prefix,
    }
    .format_canonical())
}

/// Merges a received remote HLC into the local HLC, enforcing `MAX_CLOCK_DRIFT_MS`.
pub fn receive_hlc(
    last_hlc: &str,
    remote_hlc: &str,
    device_id: &str,
    now_ms: u64,
) -> Result<String, SyncError> {
    let remote = HlcTimestamp::parse(remote_hlc)?;
    let drift = remote.physical_ms as i64 - now_ms as i64;
    if drift > MAX_CLOCK_DRIFT_MS {
        return Err(SyncError::ClockSkewTooLarge { drift_ms: drift });
    }

    let node_prefix = device_node_prefix(device_id);
    let prev = if last_hlc.is_empty() {
        HlcTimestamp {
            physical_ms: 0,
            logical: 0,
            node_prefix: node_prefix.clone(),
        }
    } else {
        HlcTimestamp::parse(last_hlc)?
    };

    let max_phys = prev.physical_ms.max(remote.physical_ms).max(now_ms);
    let logical = if max_phys == prev.physical_ms && max_phys == remote.physical_ms {
        prev.logical.max(remote.logical).saturating_add(1)
    } else if max_phys == prev.physical_ms {
        prev.logical.saturating_add(1)
    } else if max_phys == remote.physical_ms {
        remote.logical.saturating_add(1)
    } else {
        0
    };

    Ok(HlcTimestamp {
        physical_ms: max_phys,
        logical,
        node_prefix,
    }
    .format_canonical())
}

/// Generates a cryptographically random RFC 9562 UUIDv4 string.
pub fn new_uuid_v4() -> String {
    let mut bytes = [0u8; 16];
    let rng = SystemRandom::new();
    rng.fill(&mut bytes).expect("system CSPRNG unavailable");
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    format_uuid(&bytes)
}

/// Generates a time-ordered RFC 9562 UUIDv7 string using `unix_ms` + CSPRNG tail.
pub fn new_uuid_v7(unix_ms: u64) -> String {
    let mut bytes = [0u8; 16];
    let rng = SystemRandom::new();
    rng.fill(&mut bytes).expect("system CSPRNG unavailable");

    let ts = unix_ms & 0x0000_ffff_ffff_ffff;
    bytes[0] = ((ts >> 40) & 0xff) as u8;
    bytes[1] = ((ts >> 32) & 0xff) as u8;
    bytes[2] = ((ts >> 24) & 0xff) as u8;
    bytes[3] = ((ts >> 16) & 0xff) as u8;
    bytes[4] = ((ts >> 8) & 0xff) as u8;
    bytes[5] = (ts & 0xff) as u8;
    bytes[6] = (bytes[6] & 0x0f) | 0x70;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    format_uuid(&bytes)
}

fn format_uuid(b: &[u8; 16]) -> String {
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]
    )
}
