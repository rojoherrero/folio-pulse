use crate::sync_runtime::ListenerState;
use crate::ui::theme;
use crate::ui::views::sync_modal::SyncModalAction;
use crate::ui::views::sync_modal::state::{SyncModalState, short_fingerprint};
use egui::{RichText, Ui, Vec2};
use std::time::Duration;

pub(super) fn render_pair_tab(ui: &mut Ui, state: &mut SyncModalState) -> SyncModalAction {
    let mut action = SyncModalAction::None;
    let is_listening = matches!(
        state.snapshot.listener_state,
        ListenerState::Listening { .. }
    );

    theme::card_frame().show(ui, |ui| {
        ui.label(
            RichText::new("Pair Mobile or Desktop Device (LAN Only)")
                .size(14.0)
                .strong()
                .color(theme::TEXT_PRIMARY),
        );
        ui.label(
            RichText::new(
                "Generates a single-use 256-bit pairing token valid for 120 seconds over pinned mTLS 1.3. Closing this window or switching tabs immediately cancels pairing.",
            )
            .size(11.5)
            .color(theme::TEXT_SECONDARY),
        );
        ui.add_space(8.0);

        let checkbox_resp = ui.checkbox(
            &mut state.include_api_keys,
            "Include Eulerpool / CoinGecko API keys during pairing (optional)",
        );
        if checkbox_resp.changed() && state.active_pairing.is_some() && is_listening {
            // Token privilege is bound at creation; rotate immediately when toggled while active.
            action = SyncModalAction::ArmPairing {
                share_api_keys: state.include_api_keys,
            };
        }

        ui.add_space(8.0);

        if !is_listening {
            ui.label(
                RichText::new(
                    "LAN Sync listener is not active. Enable LAN Sync and verify a private LAN interface in \"Devices & Status\" first.",
                )
                .size(12.0)
                .color(theme::WARNING_AMBER),
            );
            return;
        }

        state.ensure_qr_texture(ui.ctx());

        let pairing_expired = state
            .active_pairing
            .as_ref()
            .is_some_and(|p| p.is_expired());

        if pairing_expired {
            state.clear_pairing();
            action = SyncModalAction::DisarmPairing;
            state.feedback = Some((
                "Pairing QR expired after 120s. Click Generate Pairing QR for a fresh token."
                    .into(),
                true,
            ));
        }

        if let Some(view) = &state.active_pairing {
            let remaining = view.remaining_secs();
            ui.ctx().request_repaint_after(Duration::from_secs(1));

            ui.vertical_centered(|ui| {
                if let Some(tex) = &view.texture {
                    ui.add(egui::Image::new((tex.id(), Vec2::splat(220.0))));
                } else if let Some(err) = &view.qr_error {
                    ui.label(RichText::new(err).color(theme::NEGATIVE_RED));
                }

                ui.add_space(6.0);
                let timer_color = if remaining <= 20 {
                    theme::WARNING_AMBER
                } else {
                    theme::ACCENT_CYAN
                };
                ui.label(
                    RichText::new(format!("Expires in {remaining}s"))
                        .size(13.0)
                        .strong()
                        .color(timer_color),
                );
                ui.label(
                    RichText::new(format!(
                        "LAN {}:{} · Cert {}",
                        view.lan_ip,
                        view.port,
                        short_fingerprint(&state.snapshot.cert_sha256)
                    ))
                    .size(11.5)
                    .monospace()
                    .color(theme::TEXT_MUTED),
                );
                if view.share_api_keys {
                    ui.label(
                        RichText::new("API keys WILL be transferred inside mTLS 1.3 once paired.")
                            .size(11.5)
                            .color(theme::WARNING_AMBER),
                    );
                }

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Copy Pairing URI").clicked() {
                        ui.ctx().copy_text(view.qr_uri.clone());
                        state.feedback = Some(("One-time pairing URI copied.".into(), false));
                    }
                    if ui.button("Regenerate QR").clicked() {
                        action = SyncModalAction::ArmPairing {
                            share_api_keys: state.include_api_keys,
                        };
                    }
                    if ui.button("Cancel Pairing").clicked() {
                        action = SyncModalAction::DisarmPairing;
                    }
                });
            });
        } else {
            ui.vertical_centered(|ui| {
                ui.add_space(6.0);
                if ui
                    .button(RichText::new("Generate Pairing QR").strong().size(14.0))
                    .clicked()
                {
                    action = SyncModalAction::ArmPairing {
                        share_api_keys: state.include_api_keys,
                    };
                }
                ui.add_space(6.0);
            });
        }
    });

    ui.add_space(10.0);
    render_desktop_connect_foldout(ui, state, &mut action);

    action
}

fn render_desktop_connect_foldout(
    ui: &mut Ui,
    state: &mut SyncModalState,
    action: &mut SyncModalAction,
) {
    egui::CollapsingHeader::new(
        RichText::new("Connect to another Desktop (Paste Pairing URI)")
            .size(12.5)
            .color(theme::TEXT_SECONDARY),
    )
    .default_open(false)
    .show(ui, |ui| {
        ui.label(
            RichText::new(
                "Paste a foliopulse://pair?... URI copied from another Desktop on your home LAN to pair and sync immediately.",
            )
            .size(11.5)
            .color(theme::TEXT_MUTED),
        );
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut state.paste_uri_draft)
                    .desired_width(390.0)
                    .hint_text("foliopulse://pair?v=1&..."),
            );
            let can_submit =
                !state.pairing_client_busy && !state.paste_uri_draft.trim().is_empty();
            let label = if state.pairing_client_busy {
                "Pairing…"
            } else {
                "Pair & Sync"
            };
            if ui
                .add_enabled(can_submit, egui::Button::new(label))
                .clicked()
            {
                *action = SyncModalAction::PairWithUri(state.paste_uri_draft.trim().to_string());
            }
        });
    });
}
