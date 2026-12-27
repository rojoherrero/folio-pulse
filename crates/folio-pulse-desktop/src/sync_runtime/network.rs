use folio_pulse_core::sync::cert::sanitize_device_name;
use folio_pulse_core::sync::lan_guard::{LanPolicy, is_allowed_lan_ip};
use std::net::IpAddr;

/// A candidate private LAN network interface available for binding the mTLS sync listener.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LanInterfaceCandidate {
    pub name: String,
    pub ip: IpAddr,
    pub is_virtual: bool,
    pub is_primary: bool,
}

impl LanInterfaceCandidate {
    pub fn display_label(&self) -> String {
        let mut tags = Vec::new();
        if self.is_primary {
            tags.push("primary");
        }
        if self.is_virtual {
            tags.push("virtual");
        }
        if tags.is_empty() {
            format!("{} ({})", self.ip, self.name)
        } else {
            format!("{} ({}, {})", self.ip, self.name, tags.join(", "))
        }
    }
}

/// Returns `true` for container, hypervisor, loopback, or tunnel interface names that should
/// not be chosen over a physical Wi-Fi / Ethernet LAN interface by default.
pub fn is_virtual_interface_name(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    if lower == "lo" || lower.starts_with("lo:") {
        return true;
    }
    const VIRTUAL_PREFIXES: &[&str] = &[
        "docker",
        "br-",
        "virbr",
        "veth",
        "cni",
        "flannel",
        "podman",
        "kube",
        "lxc",
        "lxd",
        "tun",
        "tap",
        "utun",
        "wg",
        "tailscale",
        "zt",
        "vmnet",
        "vboxnet",
    ];
    VIRTUAL_PREFIXES.iter().any(|prefix| lower.starts_with(prefix))
}

/// Discovers local LAN interfaces on this host strictly filtered through `LanPolicy::StrictLanOnly`.
pub fn discover_lan_interfaces() -> Vec<LanInterfaceCandidate> {
    let Ok(addrs) = if_addrs::get_if_addrs() else {
        return Vec::new();
    };
    let raw: Vec<(String, IpAddr)> = addrs
        .into_iter()
        .filter(|iface| !iface.is_loopback())
        .map(|iface| {
            let ip = iface.ip();
            (iface.name, ip)
        })
        .collect();
    let default_iface = detect_linux_default_route_iface();
    rank_lan_interfaces(raw, default_iface.as_deref())
}

/// Pure, testable interface filter & ranker enforcing `LanPolicy::StrictLanOnly`.
pub fn rank_lan_interfaces(
    raw: Vec<(String, IpAddr)>,
    default_route_iface: Option<&str>,
) -> Vec<LanInterfaceCandidate> {
    let mut seen_ips = std::collections::HashSet::new();
    let mut candidates: Vec<LanInterfaceCandidate> = raw
        .into_iter()
        .filter(|(_, ip)| is_allowed_lan_ip(*ip, LanPolicy::StrictLanOnly))
        .filter(|(_, ip)| seen_ips.insert(*ip))
        .map(|(name, ip)| {
            let is_virtual = is_virtual_interface_name(&name);
            LanInterfaceCandidate {
                name,
                ip,
                is_virtual,
                is_primary: false,
            }
        })
        .collect();

    candidates.sort_by_key(|c| {
        let on_default = default_route_iface.is_some_and(|d| d == c.name);
        let is_ipv4_private = matches!(c.ip, IpAddr::V4(v4) if v4.is_private());
        let is_ipv4 = c.ip.is_ipv4();
        (
            c.is_virtual,     // physical first
            !on_default,      // default-route interface first
            !is_ipv4_private, // RFC 1918 IPv4 preferred over link-local/IPv6
            !is_ipv4,         // IPv4 before IPv6
            c.name.clone(),
            c.ip.to_string(),
        )
    });

    if let Some(first) = candidates.first_mut()
        && !first.is_virtual
    {
        first.is_primary = true;
    }

    candidates
}

/// Resolves the concrete LAN IP to bind, honoring a valid `preferred_bind_ip` override when set,
/// and falling back to the top ranked physical LAN interface.
pub fn select_bind_ip(
    candidates: &[LanInterfaceCandidate],
    preferred_bind_ip: &str,
) -> Option<IpAddr> {
    let trimmed = preferred_bind_ip.trim();
    if !trimmed.is_empty()
        && let Ok(parsed) = trimmed.parse::<IpAddr>()
        && is_allowed_lan_ip(parsed, LanPolicy::StrictLanOnly)
        && candidates.iter().any(|c| c.ip == parsed)
    {
        return Some(parsed);
    }

    candidates
        .iter()
        .find(|c| !c.is_virtual)
        .or_else(|| candidates.first())
        .map(|c| c.ip)
}

/// Returns a friendly default Desktop device name seeded from the local OS hostname.
pub fn default_desktop_device_name() -> String {
    let host = std::fs::read_to_string("/etc/hostname")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            std::env::var("HOSTNAME")
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        });

    match host {
        Some(h) => sanitize_device_name(&format!("Folio Pulse ({h})")),
        None => "Folio Pulse Desktop".to_string(),
    }
}

/// Reads `/proc/net/route` on Linux (zero network packets, zero external IPs) to find the
/// interface carrying the default route (`Destination == 00000000`).
fn detect_linux_default_route_iface() -> Option<String> {
    let content = std::fs::read_to_string("/proc/net/route").ok()?;
    parse_linux_default_route_iface(&content)
}

/// Pure parser for `/proc/net/route` contents.
pub fn parse_linux_default_route_iface(proc_net_route: &str) -> Option<String> {
    for line in proc_net_route.lines().skip(1) {
        let mut fields = line.split_whitespace();
        let iface = fields.next()?;
        let dest = fields.next()?;
        let _gateway = fields.next()?;
        let flags_hex = fields.next()?;
        let flags = u32::from_str_radix(flags_hex, 16).unwrap_or(0);
        // RTF_UP (0x1) and default destination 00000000
        if dest == "00000000" && (flags & 0x1) != 0 {
            return Some(iface.to_string());
        }
    }
    None
}
