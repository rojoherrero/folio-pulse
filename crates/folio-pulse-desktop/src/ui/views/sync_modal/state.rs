use crate::sync_runtime::SyncOverviewSnapshot;
use crate::ui::views::sync_modal::qr_render::build_qr_color_image;
use chrono::{DateTime, Local};
use egui::{Context, TextureHandle, TextureOptions};
use folio_pulse_core::ports::repository::AppSettings;
use std::collections::HashMap;
use std::net::IpAddr;
use std::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncModalTab {
    Devices,
    Pair,
}

pub struct ActivePairingView {
    pub qr_uri: String,
    pub expires_at: Instant,
    pub share_api_keys: bool,
    pub lan_ip: IpAddr,
    pub port: u16,
    pub texture: Option<TextureHandle>,
    pub qr_error: Option<String>,
}

impl ActivePairingView {
    pub fn remaining_secs(&self) -> u64 {
        self.expires_at
            .saturating_duration_since(Instant::now())
            .as_secs()
    }

    pub fn is_expired(&self) -> bool {
        Instant::now() >= self.expires_at
    }
}

pub struct SyncModalState {
    pub open: bool,
    pub active_tab: SyncModalTab,
    pub snapshot: SyncOverviewSnapshot,
    pub device_name_draft: String,
    pub lan_sync_enabled_draft: bool,
    pub bind_ip_draft: String,
    pub port_draft: String,
    pub include_api_keys: bool,
    pub active_pairing: Option<ActivePairingView>,
    pub pending_revoke_peer_id: Option<String>,
    pub manual_endpoint_peer_id: Option<String>,
    pub manual_ip_draft: String,
    pub manual_port_draft: String,
    pub syncing_peers: HashMap<String, bool>,
    pub paste_uri_draft: String,
    pub pairing_client_busy: bool,
    pub feedback: Option<(String, bool)>,
    pub network_error: Option<String>,
}

impl Default for SyncModalState {
    fn default() -> Self {
        Self {
            open: false,
            active_tab: SyncModalTab::Devices,
            snapshot: SyncOverviewSnapshot::default(),
            device_name_draft: String::new(),
            lan_sync_enabled_draft: true,
            bind_ip_draft: String::new(),
            port_draft: folio_pulse_core::sync::DEFAULT_SYNC_PORT.to_string(),
            include_api_keys: false,
            active_pairing: None,
            pending_revoke_peer_id: None,
            manual_endpoint_peer_id: None,
            manual_ip_draft: String::new(),
            manual_port_draft: folio_pulse_core::sync::DEFAULT_SYNC_PORT.to_string(),
            syncing_peers: HashMap::new(),
            paste_uri_draft: String::new(),
            pairing_client_busy: false,
            feedback: None,
            network_error: None,
        }
    }
}

impl SyncModalState {
    pub fn open_with(&mut self, settings: &AppSettings) {
        self.open = true;
        self.active_tab = SyncModalTab::Devices;
        self.lan_sync_enabled_draft = settings.lan_sync_enabled;
        self.bind_ip_draft = settings.lan_sync_bind_ip.clone();
        self.port_draft = settings.lan_sync_port.to_string();
        self.device_name_draft = self.snapshot.device_name.clone();
        self.include_api_keys = false;
        self.pending_revoke_peer_id = None;
        self.manual_endpoint_peer_id = None;
        self.feedback = None;
        self.network_error = None;
    }

    pub fn apply_snapshot(&mut self, snapshot: SyncOverviewSnapshot) {
        let prev_name = self.snapshot.device_name.clone();
        if self.device_name_draft.is_empty() || self.device_name_draft == prev_name {
            self.device_name_draft = snapshot.device_name.clone();
        }
        self.snapshot = snapshot;
    }

    pub fn set_armed_pairing(
        &mut self,
        ctx: Option<&Context>,
        qr_uri: String,
        expires_at: Instant,
        share_api_keys: bool,
        lan_ip: IpAddr,
        port: u16,
    ) {
        let (texture, qr_error) = match (ctx, build_qr_color_image(&qr_uri)) {
            (Some(c), Ok(img)) => (
                Some(c.load_texture("folio_pulse_pairing_qr", img, TextureOptions::NEAREST)),
                None,
            ),
            (None, Ok(_)) => (None, None),
            (_, Err(err)) => (None, Some(err)),
        };

        self.include_api_keys = share_api_keys;
        self.active_pairing = Some(ActivePairingView {
            qr_uri,
            expires_at,
            share_api_keys,
            lan_ip,
            port,
            texture,
            qr_error,
        });
    }

    pub fn clear_pairing(&mut self) {
        self.active_pairing = None;
    }

    pub fn has_active_pairing(&self) -> bool {
        self.active_pairing.is_some()
    }

    /// Switches tabs and returns `true` if an active pairing session was disarmed.
    pub fn switch_tab(&mut self, next: SyncModalTab) -> bool {
        let prev = self.active_tab;
        self.active_tab = next;
        if prev == SyncModalTab::Pair && next != SyncModalTab::Pair && self.has_active_pairing() {
            self.clear_pairing();
            true
        } else {
            false
        }
    }

    /// Closes the modal and returns `true` if an active pairing session was disarmed.
    pub fn close(&mut self) -> bool {
        self.open = false;
        if self.has_active_pairing() {
            self.clear_pairing();
            true
        } else {
            false
        }
    }

    pub fn ensure_qr_texture(&mut self, ctx: &Context) {
        if let Some(view) = &mut self.active_pairing
            && view.texture.is_none()
            && view.qr_error.is_none()
        {
            match build_qr_color_image(&view.qr_uri) {
                Ok(img) => {
                    view.texture = Some(ctx.load_texture(
                        "folio_pulse_pairing_qr",
                        img,
                        TextureOptions::NEAREST,
                    ));
                }
                Err(err) => {
                    view.qr_error = Some(err);
                }
            }
        }
    }

    pub fn active_peer_count(&self) -> usize {
        self.snapshot.peers.iter().filter(|p| !p.revoked).count()
    }
}

pub fn short_fingerprint(fp: &str) -> String {
    if fp.len() <= 16 {
        return fp.to_uppercase();
    }
    let upper = fp.to_ascii_uppercase();
    format!("{}…{}", &upper[..8], &upper[upper.len() - 8..])
}

pub fn format_rfc3339_local(ts: Option<&str>) -> String {
    let Some(raw) = ts else {
        return "Never".to_string();
    };
    DateTime::parse_from_rfc3339(raw)
        .map(|dt| {
            dt.with_timezone(&Local)
                .format("%Y-%m-%d %H:%M")
                .to_string()
        })
        .unwrap_or_else(|_| raw.to_string())
}
