use crate::sync::cert::DeviceIdentity;
use crate::sync::lan_guard::{LanEndpoint, LanPolicy, verify_lan_ip};
use crate::sync::{PROTOCOL_VERSION, SyncError};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ring::rand::{SecureRandom, SystemRandom};
use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use subtle::ConstantTimeEq;

pub const DEFAULT_PAIRING_TTL_SECS: u64 = 120;
const PAIRING_URI_PREFIX: &str = "foliopulse://pair?";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairingQrPayload {
    pub protocol_version: u16,
    pub device_id: String,
    pub cert_sha256: String,
    pub pairing_token: String,
    pub port: u16,
    pub lan_ips: Vec<IpAddr>,
    pub device_name: String,
}

impl PairingQrPayload {
    pub fn to_uri(&self) -> String {
        let ips = self
            .lan_ips
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(",");
        format!(
            "{PAIRING_URI_PREFIX}v={}&id={}&fp={}&tok={}&port={}&ips={}&name={}",
            self.protocol_version,
            percent_encode(&self.device_id),
            self.cert_sha256.to_ascii_lowercase(),
            self.pairing_token,
            self.port,
            percent_encode(&ips),
            percent_encode(&self.device_name),
        )
    }

    pub fn endpoints(&self, policy: LanPolicy) -> Result<Vec<LanEndpoint>, SyncError> {
        let mut out = Vec::with_capacity(self.lan_ips.len());
        for &ip in &self.lan_ips {
            out.push(LanEndpoint::new(ip, self.port, policy)?);
        }
        Ok(out)
    }
}

/// Parses and validates a `foliopulse://pair?...` QR URI, enforcing `LanGuard` on all IPs.
pub fn parse_pairing_uri(uri: &str, policy: LanPolicy) -> Result<PairingQrPayload, SyncError> {
    let query = uri
        .trim()
        .strip_prefix(PAIRING_URI_PREFIX)
        .ok_or_else(|| SyncError::InvalidPayload("URI must start with foliopulse://pair?".into()))?;

    let mut version: Option<u16> = None;
    let mut device_id: Option<String> = None;
    let mut cert_sha256: Option<String> = None;
    let mut pairing_token: Option<String> = None;
    let mut port: Option<u16> = None;
    let mut lan_ips: Vec<IpAddr> = Vec::new();
    let mut device_name = String::from("Desktop");

    for pair in query.split('&') {
        let Some((k, v)) = pair.split_once('=') else {
            continue;
        };
        let decoded = percent_decode(v)?;
        match k {
            "v" => {
                version = Some(
                    decoded
                        .parse::<u16>()
                        .map_err(|_| SyncError::InvalidPayload("invalid protocol version".into()))?,
                );
            }
            "id" => device_id = Some(decoded),
            "fp" => cert_sha256 = Some(decoded.to_ascii_lowercase()),
            "tok" => pairing_token = Some(decoded),
            "port" => {
                port = Some(
                    decoded
                        .parse::<u16>()
                        .map_err(|_| SyncError::InvalidPayload("invalid port".into()))?,
                );
            }
            "ips" => {
                for ip_str in decoded.split(',').filter(|s| !s.trim().is_empty()) {
                    let ip: IpAddr = ip_str.trim().parse().map_err(|_| {
                        SyncError::InvalidPayload(format!("invalid LAN IP '{ip_str}'"))
                    })?;
                    verify_lan_ip(ip, policy)?;
                    lan_ips.push(ip);
                }
            }
            "name" if !decoded.trim().is_empty() => {
                device_name = decoded;
            }
            _ => {}
        }
    }

    let protocol_version = version.ok_or_else(|| SyncError::InvalidPayload("missing v".into()))?;
    if protocol_version != PROTOCOL_VERSION {
        return Err(SyncError::Protocol(format!(
            "unsupported pairing protocol version {protocol_version}"
        )));
    }
    let device_id = device_id
        .filter(|s| !s.is_empty())
        .ok_or_else(|| SyncError::InvalidPayload("missing id".into()))?;
    let cert_sha256 = cert_sha256
        .filter(|s| s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit()))
        .ok_or_else(|| SyncError::InvalidPayload("invalid or missing cert fingerprint".into()))?;
    let pairing_token = pairing_token
        .filter(|s| s.len() >= 32)
        .ok_or_else(|| SyncError::InvalidPayload("invalid or missing pairing token".into()))?;
    let port = port
        .filter(|&p| p > 0)
        .ok_or_else(|| SyncError::InvalidPayload("invalid or missing port".into()))?;
    if lan_ips.is_empty() {
        return Err(SyncError::InvalidPayload(
            "pairing URI contains no valid LAN IP addresses".into(),
        ));
    }

    Ok(PairingQrPayload {
        protocol_version,
        device_id,
        cert_sha256,
        pairing_token,
        port,
        lan_ips,
        device_name,
    })
}

/// Ephemeral, single-use pairing session armed while Desktop's Pair modal is open.
pub struct PairingSession {
    qr_payload: PairingQrPayload,
    expires_at: Instant,
    share_api_keys: bool,
    consumed: AtomicBool,
}

impl PairingSession {
    pub fn start(
        identity: &DeviceIdentity,
        lan_ips: Vec<IpAddr>,
        port: u16,
        share_api_keys: bool,
        ttl: Duration,
        policy: LanPolicy,
    ) -> Result<Self, SyncError> {
        if port == 0 {
            return Err(SyncError::InvalidPayload("pairing port must be non-zero".into()));
        }
        if lan_ips.is_empty() {
            return Err(SyncError::InvalidPayload(
                "at least one LAN IP is required to start pairing".into(),
            ));
        }
        for &ip in &lan_ips {
            verify_lan_ip(ip, policy)?;
        }

        let mut token_bytes = [0u8; 32];
        SystemRandom::new()
            .fill(&mut token_bytes)
            .map_err(|_| SyncError::Pairing("CSPRNG failure generating pairing token".into()))?;
        let pairing_token = URL_SAFE_NO_PAD.encode(token_bytes);

        let qr_payload = PairingQrPayload {
            protocol_version: PROTOCOL_VERSION,
            device_id: identity.device_id.clone(),
            cert_sha256: identity.cert_sha256.clone(),
            pairing_token,
            port,
            lan_ips,
            device_name: identity.device_name.clone(),
        };

        Ok(Self {
            qr_payload,
            expires_at: Instant::now() + ttl,
            share_api_keys,
            consumed: AtomicBool::new(false),
        })
    }

    pub fn qr_payload(&self) -> &PairingQrPayload {
        &self.qr_payload
    }

    pub fn qr_uri(&self) -> String {
        self.qr_payload.to_uri()
    }

    pub fn is_active(&self) -> bool {
        !self.consumed.load(Ordering::SeqCst) && Instant::now() <= self.expires_at
    }

    /// Verifies `presented_token` in constant time, enforces TTL, and consumes the single-use
    /// session atomically. Returns whether Desktop opted in to share API keys during pairing.
    pub fn verify_and_consume(&self, presented_token: &str) -> Result<bool, SyncError> {
        if Instant::now() > self.expires_at {
            return Err(SyncError::Pairing("pairing session expired".into()));
        }
        let expected = self.qr_payload.pairing_token.as_bytes();
        let actual = presented_token.as_bytes();
        let matches = expected.len() == actual.len() && bool::from(expected.ct_eq(actual));
        if !matches {
            return Err(SyncError::Pairing("invalid pairing token".into()));
        }
        if self.consumed.swap(true, Ordering::SeqCst) {
            return Err(SyncError::Pairing("pairing token already used".into()));
        }
        Ok(self.share_api_keys)
    }
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        let is_unreserved =
            b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~');
        if is_unreserved {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

fn percent_decode(input: &str) -> Result<String, SyncError> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return Err(SyncError::InvalidPayload("truncated percent-encoding".into()));
            }
            let hex_str = std::str::from_utf8(&bytes[i + 1..i + 3])
                .map_err(|_| SyncError::InvalidPayload("invalid utf8 in percent-encoding".into()))?;
            let val = u8::from_str_radix(hex_str, 16)
                .map_err(|_| SyncError::InvalidPayload("invalid hex in percent-encoding".into()))?;
            out.push(val);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out)
        .map_err(|_| SyncError::InvalidPayload("invalid utf8 in URI parameter".into()))
}
