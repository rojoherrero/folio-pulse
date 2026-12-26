use crate::sync::SyncError;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

/// Controls which IP addresses are permitted for LAN sync sockets.
/// Production code MUST always use `LanPolicy::StrictLanOnly`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LanPolicy {
    /// Permits only private RFC 1918 IPv4, IPv4 link-local, IPv6 ULA, and IPv6 link-local.
    StrictLanOnly,
    /// Same as `StrictLanOnly` plus loopback (`127.0.0.1` / `::1`) for automated local tests.
    AllowLoopbackForTests,
}

/// Validated LAN socket endpoint.
/// Holds an `IpAddr` (never a hostname) so external DNS lookups are structurally impossible.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LanEndpoint {
    ip: IpAddr,
    port: u16,
}

impl LanEndpoint {
    pub fn new(ip: IpAddr, port: u16, policy: LanPolicy) -> Result<Self, SyncError> {
        if port == 0 {
            return Err(SyncError::InvalidPayload("sync port must be non-zero".into()));
        }
        verify_lan_ip(ip, policy)?;
        Ok(Self { ip, port })
    }

    pub fn parse_ip(ip_str: &str, port: u16, policy: LanPolicy) -> Result<Self, SyncError> {
        let ip: IpAddr = ip_str.trim().parse().map_err(|_| {
            SyncError::InvalidPayload(format!("'{ip_str}' is not a literal IP address"))
        })?;
        Self::new(ip, port, policy)
    }

    pub fn ip(self) -> IpAddr {
        self.ip
    }

    pub fn port(self) -> u16 {
        self.port
    }

    pub fn socket_addr(self) -> SocketAddr {
        SocketAddr::new(self.ip, self.port)
    }
}

/// Defense-in-depth gate rejecting any public/WAN, multicast, broadcast, or unspecified address.
pub fn verify_lan_ip(ip: IpAddr, policy: LanPolicy) -> Result<(), SyncError> {
    if is_allowed_lan_ip(ip, policy) {
        Ok(())
    } else {
        let reason = if ip.is_loopback() {
            "loopback is disabled under StrictLanOnly policy"
        } else if ip.is_unspecified() {
            "unspecified address is not permitted"
        } else if ip.is_multicast() {
            "multicast address is not permitted"
        } else {
            "address is outside private LAN subnets (RFC 1918 / link-local / IPv6 ULA)"
        };
        Err(SyncError::NonLanAddress {
            ip: ip.to_string(),
            reason: reason.to_string(),
        })
    }
}

pub fn is_allowed_lan_ip(ip: IpAddr, policy: LanPolicy) -> bool {
    match ip {
        IpAddr::V4(v4) => is_allowed_ipv4(v4, policy),
        IpAddr::V6(v6) => is_allowed_ipv6(v6, policy),
    }
}

fn is_allowed_ipv4(ip: Ipv4Addr, policy: LanPolicy) -> bool {
    if ip.is_loopback() {
        return policy == LanPolicy::AllowLoopbackForTests;
    }
    ip.is_private() || ip.is_link_local()
}

fn is_allowed_ipv6(ip: Ipv6Addr, policy: LanPolicy) -> bool {
    if let Some(mapped_v4) = ip.to_ipv4_mapped() {
        return is_allowed_ipv4(mapped_v4, policy);
    }
    if ip.is_loopback() {
        return policy == LanPolicy::AllowLoopbackForTests;
    }
    let seg0 = ip.segments()[0];
    let is_ula = (seg0 & 0xfe00) == 0xfc00; // fc00::/7
    let is_link_local = (seg0 & 0xffc0) == 0xfe80; // fe80::/10
    is_ula || is_link_local
}
