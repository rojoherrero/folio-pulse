use folio_pulse_core::sync::lan_guard::{LanPolicy, is_allowed_lan_ip};
use mdns_sd::{ServiceDaemon, ServiceEvent, ServiceInfo};
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};

pub const MDNS_SERVICE_TYPE: &str = "_foliopulse._tcp.local.";

/// Peer discovered on the local network via mDNS (`_foliopulse._tcp.local.`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredLanPeer {
    pub id_prefix: String,
    pub device_name: String,
    pub ip: IpAddr,
    pub port: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MdnsPeerEvent {
    Resolved(DiscoveredLanPeer),
    Removed { fullname: String },
}

/// Manages mDNS advertisement & browsing for `_foliopulse._tcp.local.` strictly on LAN IPs.
pub struct MdnsHandle {
    daemon: ServiceDaemon,
    registered_fullname: Option<String>,
    shutdown: Arc<AtomicBool>,
    browse_thread: Option<JoinHandle<()>>,
}

impl MdnsHandle {
    pub fn start(
        device_id: &str,
        device_name: &str,
        bind_ip: IpAddr,
        port: u16,
        on_peer_event: Arc<dyn Fn(MdnsPeerEvent) + Send + Sync>,
    ) -> Result<Self, String> {
        if !is_allowed_lan_ip(bind_ip, LanPolicy::StrictLanOnly) {
            return Err(format!("refusing to advertise non-LAN IP {bind_ip}"));
        }

        let daemon = ServiceDaemon::new().map_err(|e| format!("mDNS daemon init: {e}"))?;
        let own_id_prefix = device_id_prefix(device_id);
        let instance_name = format!("foliopulse-{own_id_prefix}");
        let host_name = format!("{instance_name}.local.");
        let clean_name = sanitize_mdns_name(device_name);

        let mut properties = HashMap::new();
        properties.insert("v".to_string(), "1".to_string());
        properties.insert("id".to_string(), own_id_prefix.clone());
        properties.insert("name".to_string(), clean_name);

        let service_info = ServiceInfo::new(
            MDNS_SERVICE_TYPE,
            &instance_name,
            &host_name,
            bind_ip,
            port,
            Some(properties),
        )
        .map_err(|e| format!("mDNS service info: {e}"))?;

        let registered_fullname = service_info.get_fullname().to_string();
        daemon
            .register(service_info)
            .map_err(|e| format!("mDNS register: {e}"))?;

        let shutdown = Arc::new(AtomicBool::new(false));
        let browse_thread = match daemon.browse(MDNS_SERVICE_TYPE) {
            Ok(receiver) => {
                let shutdown_bg = shutdown.clone();
                Some(thread::spawn(move || {
                    while !shutdown_bg.load(Ordering::SeqCst) {
                        match receiver.recv_timeout(std::time::Duration::from_millis(250)) {
                            Ok(ServiceEvent::ServiceResolved(info)) => {
                                let id_prefix = info
                                    .get_property_val_str("id")
                                    .unwrap_or_default()
                                    .to_ascii_lowercase();
                                if id_prefix.is_empty() || id_prefix == own_id_prefix {
                                    continue;
                                }
                                let Some(ip) = pick_lan_address(info.get_addresses()) else {
                                    continue;
                                };
                                let peer_name = info
                                    .get_property_val_str("name")
                                    .filter(|s| !s.trim().is_empty())
                                    .unwrap_or("Folio Pulse Peer")
                                    .to_string();
                                on_peer_event(MdnsPeerEvent::Resolved(DiscoveredLanPeer {
                                    id_prefix,
                                    device_name: peer_name,
                                    ip,
                                    port: info.get_port(),
                                }));
                            }
                            Ok(ServiceEvent::ServiceRemoved(_, fullname)) => {
                                on_peer_event(MdnsPeerEvent::Removed { fullname });
                            }
                            Ok(_) => {}
                            Err(flume_err) => {
                                let msg = flume_err.to_string();
                                if msg.contains("disconnected") {
                                    break;
                                }
                            }
                        }
                    }
                }))
            }
            Err(_) => None,
        };

        Ok(Self {
            daemon,
            registered_fullname: Some(registered_fullname),
            shutdown,
            browse_thread,
        })
    }

    pub fn stop(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
        let _ = self.daemon.stop_browse(MDNS_SERVICE_TYPE);
        if let Some(fullname) = self.registered_fullname.take() {
            let _ = self.daemon.unregister(&fullname);
        }
        if let Some(handle) = self.browse_thread.take() {
            let _ = handle.join();
        }
        let _ = self.daemon.shutdown();
    }
}

impl Drop for MdnsHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

/// First 12 lowercase hex characters of `device_id` (hyphens stripped) per sync-protocol v1.
pub fn device_id_prefix(device_id: &str) -> String {
    device_id
        .chars()
        .filter(|c| c.is_ascii_hexdigit())
        .take(12)
        .collect::<String>()
        .to_ascii_lowercase()
}

/// Sanitizes a friendly device name for mDNS TXT records (max 32 chars, single-line).
pub fn sanitize_mdns_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .chars()
        .take(32)
        .collect();
    if cleaned.is_empty() {
        "Folio Pulse".to_string()
    } else {
        cleaned
    }
}

fn pick_lan_address(addresses: &std::collections::HashSet<IpAddr>) -> Option<IpAddr> {
    let mut valid: Vec<IpAddr> = addresses
        .iter()
        .copied()
        .filter(|ip| is_allowed_lan_ip(*ip, LanPolicy::StrictLanOnly))
        .collect();
    valid.sort_by_key(|ip| match ip {
        IpAddr::V4(v4) if v4.is_private() => (0, ip.to_string()),
        IpAddr::V4(_) => (1, ip.to_string()),
        IpAddr::V6(_) => (2, ip.to_string()),
    });
    valid.into_iter().next()
}
