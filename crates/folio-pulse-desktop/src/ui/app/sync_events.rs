use super::FolioPulseApp;
use crate::sync_runtime::{DesktopSyncCommand, DesktopSyncEvent};
use crate::ui::theme;
use crate::ui::views::sync_modal::SyncModalAction;
use crate::worker::WorkerCommand;
use folio_pulse_core::ports::repository::AppSettings;
use folio_pulse_core::sync::transport::SyncReport;

impl FolioPulseApp {
    pub(super) fn apply_sync_config_from_settings(&mut self) {
        self.sync.send(DesktopSyncCommand::ApplyConfig {
            enabled: self.settings.lan_sync_enabled,
            preferred_bind_ip: self.settings.lan_sync_bind_ip.clone(),
            preferred_port: self.settings.lan_sync_port,
        });
    }

    pub(super) fn process_sync_events(&mut self, ctx: &egui::Context) {
        for event in self.sync.poll_events() {
            match event {
                DesktopSyncEvent::SnapshotUpdated(snapshot) => {
                    self.sync_modal.apply_snapshot(snapshot);
                }
                DesktopSyncEvent::PairingArmed {
                    qr_uri,
                    expires_at,
                    share_api_keys,
                    lan_ip,
                    port,
                } => {
                    self.sync_modal.set_armed_pairing(
                        Some(ctx),
                        qr_uri,
                        expires_at,
                        share_api_keys,
                        lan_ip,
                        port,
                    );
                    self.sync_modal.feedback = None;
                }
                DesktopSyncEvent::PairingDisarmed => {
                    self.sync_modal.clear_pairing();
                }
                DesktopSyncEvent::PeerPaired {
                    peer_name,
                    peer_ip,
                    shared_api_keys,
                } => {
                    self.sync_modal.clear_pairing();
                    let extra = if shared_api_keys {
                        " (API keys transferred)"
                    } else {
                        ""
                    };
                    let msg = format!("Paired with {peer_name} ({peer_ip}){extra}.");
                    self.sync_modal.feedback = Some((msg.clone(), false));
                    self.status_banner = Some((msg, theme::POSITIVE_GREEN));
                }
                DesktopSyncEvent::IncomingSyncCompleted(report) => {
                    let msg = format_sync_report_summary(&report);
                    self.sync_modal.feedback = Some((msg.clone(), false));
                    self.status_banner = Some((msg, theme::POSITIVE_GREEN));
                    // Reload dashboard directly from SQLite (zero unexpected internet API traffic).
                    self.worker.send(WorkerCommand::LoadDashboard);
                }
                DesktopSyncEvent::ManualSyncFinished {
                    peer_device_id,
                    result,
                } => {
                    self.sync_modal.syncing_peers.remove(&peer_device_id);
                    match result {
                        Ok(report) => {
                            let msg = format_sync_report_summary(&report);
                            self.sync_modal.feedback = Some((msg.clone(), false));
                            self.status_banner = Some((msg, theme::POSITIVE_GREEN));
                            self.worker.send(WorkerCommand::LoadDashboard);
                        }
                        Err(err) => {
                            let msg = format!("LAN sync failed: {err}");
                            self.sync_modal.feedback = Some((msg.clone(), true));
                            self.status_banner = Some((msg, theme::WARNING_AMBER));
                        }
                    }
                }
                DesktopSyncEvent::PairClientFinished {
                    outcome,
                    initial_sync,
                } => {
                    self.sync_modal.pairing_client_busy = false;
                    match outcome {
                        Ok(pair) => {
                            self.sync_modal.paste_uri_draft.clear();
                            let sync_suffix = match initial_sync {
                                Some(Ok(rep)) => format!(
                                    " · pulled {}, pushed {}",
                                    rep.pulled.total_applied(),
                                    rep.pushed.total_applied()
                                ),
                                Some(Err(e)) => format!(" · initial sync warning: {e}"),
                                None => String::new(),
                            };
                            let keys_note = if pair.imported_api_keys {
                                " (API keys imported)"
                            } else {
                                ""
                            };
                            let msg = format!(
                                "Paired with {}{keys_note}{sync_suffix}.",
                                pair.peer_name
                            );
                            self.sync_modal.feedback = Some((msg.clone(), false));
                            self.status_banner = Some((msg, theme::POSITIVE_GREEN));
                            self.worker.send(WorkerCommand::LoadDashboard);
                        }
                        Err(err) => {
                            let msg = format!("Pairing failed: {err}");
                            self.sync_modal.feedback = Some((msg.clone(), true));
                            self.status_banner = Some((msg, theme::NEGATIVE_RED));
                        }
                    }
                }
                DesktopSyncEvent::Warning(msg) => {
                    self.sync_modal.feedback = Some((msg.clone(), true));
                    self.status_banner = Some((msg, theme::WARNING_AMBER));
                }
            }
        }
    }

    pub(super) fn handle_sync_modal_action(&mut self, action: SyncModalAction) {
        match action {
            SyncModalAction::None => {}
            SyncModalAction::RetryListener => {
                self.apply_sync_config_from_settings();
            }
            SyncModalAction::SaveNetworkConfig {
                enabled,
                bind_ip,
                port,
            } => {
                let updated = AppSettings {
                    lan_sync_enabled: enabled,
                    lan_sync_bind_ip: bind_ip.clone(),
                    lan_sync_port: port,
                    ..self.settings.clone()
                };
                self.settings = updated.clone();
                self.worker.send(WorkerCommand::SaveSettings(updated));
                self.sync.send(DesktopSyncCommand::ApplyConfig {
                    enabled,
                    preferred_bind_ip: bind_ip,
                    preferred_port: port,
                });
            }
            SyncModalAction::UpdateDeviceName(name) => {
                self.sync.send(DesktopSyncCommand::UpdateDeviceName(name));
            }
            SyncModalAction::ArmPairing { share_api_keys } => {
                self.sync
                    .send(DesktopSyncCommand::ArmPairing { share_api_keys });
            }
            SyncModalAction::DisarmPairing => {
                self.sync.send(DesktopSyncCommand::DisarmPairing);
            }
            SyncModalAction::RevokePeer(peer_id) => {
                self.sync.send(DesktopSyncCommand::RevokePeer(peer_id));
            }
            SyncModalAction::DeletePeer(peer_id) => {
                self.sync.send(DesktopSyncCommand::DeletePeer(peer_id));
            }
            SyncModalAction::SyncWithPeer {
                peer_device_id,
                ip_str,
                port,
            } => {
                self.sync_modal
                    .syncing_peers
                    .insert(peer_device_id.clone(), true);
                self.sync.send(DesktopSyncCommand::SyncWithPeer {
                    peer_device_id,
                    ip_str,
                    port,
                });
            }
            SyncModalAction::PairWithUri(uri) => {
                self.sync_modal.pairing_client_busy = true;
                self.sync.send(DesktopSyncCommand::PairWithUri(uri));
            }
        }
    }
}

pub fn format_sync_report_summary(report: &SyncReport) -> String {
    let pulled = report.pulled.total_applied();
    let pushed = report.pushed.total_applied();
    if pulled == 0 && pushed == 0 {
        format!("Synced with {} — already up to date.", report.peer_name)
    } else {
        format!(
            "Synced with {} — pulled {pulled}, pushed {pushed} change(s).",
            report.peer_name
        )
    }
}
