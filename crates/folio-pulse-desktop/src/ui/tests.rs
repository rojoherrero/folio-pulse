use super::file_dialog::run_in_tokio;
use crate::sync_runtime::mdns::{device_id_prefix, sanitize_mdns_name};
use crate::sync_runtime::network::{
    is_virtual_interface_name, parse_linux_default_route_iface, rank_lan_interfaces, select_bind_ip,
};
use crate::ui::app::sync_events::format_sync_report_summary;
use crate::ui::views::sync_modal::SyncModalState;
use crate::ui::views::sync_modal::qr_render::build_qr_color_image;
use crate::ui::views::sync_modal::state::short_fingerprint;
use egui::Color32;
use folio_pulse_core::ports::repository::AppSettings;
use folio_pulse_core::sync::protocol::ApplyCounts;
use folio_pulse_core::sync::transport::SyncReport;
use std::net::{IpAddr, Ipv4Addr};
use std::time::{Duration, Instant};

#[test]
fn tokio_runtime_helper_runs_async_future() {
    let value = run_in_tokio(async { 42usize }).unwrap();
    assert_eq!(value, 42);
}

#[test]
fn lan_interface_ranking_filters_non_lan_and_prioritizes_physical_default_route() {
    let raw = vec![
        ("eth0".into(), IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8))), // WAN: must be dropped
        ("lo".into(), IpAddr::V4(Ipv4Addr::LOCALHOST)),         // loopback: must be dropped
        ("docker0".into(), IpAddr::V4(Ipv4Addr::new(172, 17, 0, 1))),
        ("virbr0".into(), IpAddr::V4(Ipv4Addr::new(192, 168, 122, 1))),
        ("enp3s0".into(), IpAddr::V4(Ipv4Addr::new(192, 168, 1, 20))),
        ("wlp2s0".into(), IpAddr::V4(Ipv4Addr::new(192, 168, 1, 42))),
    ];

    let ranked = rank_lan_interfaces(raw, Some("wlp2s0"));
    assert_eq!(ranked.len(), 4);
    assert_eq!(ranked[0].name, "wlp2s0");
    assert!(ranked[0].is_primary);
    assert!(!ranked[0].is_virtual);
    assert_eq!(ranked[1].name, "enp3s0");
    assert!(!ranked[1].is_virtual);
    assert!(ranked[2].is_virtual);
    assert!(ranked[3].is_virtual);

    // Auto picks primary physical LAN IP
    assert_eq!(
        select_bind_ip(&ranked, ""),
        Some(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 42)))
    );
    // Valid explicit override picks chosen LAN IP
    assert_eq!(
        select_bind_ip(&ranked, "192.168.1.20"),
        Some(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 20)))
    );
    // WAN override is rejected and falls back to primary LAN IP
    assert_eq!(
        select_bind_ip(&ranked, "1.1.1.1"),
        Some(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 42)))
    );
    assert!(is_virtual_interface_name("docker0"));
    assert!(is_virtual_interface_name("br-9a8b7c"));
    assert!(!is_virtual_interface_name("wlp2s0"));
}

#[test]
fn parses_linux_proc_net_route_default_interface() {
    let sample = "\
Iface\tDestination\tGateway\tFlags\tRefCnt\tUse\tMetric\tMask\tMTU\tWindow\tIRTT
wlp2s0\t00000000\t0101A8C0\t0003\t0\t0\t600\t00000000\t0\t0\t0
docker0\t000011AC\t00000000\t0001\t0\t0\t0\t0000FFFF\t0\t0\t0
";
    assert_eq!(
        parse_linux_default_route_iface(sample),
        Some("wlp2s0".to_string())
    );
    assert_eq!(parse_linux_default_route_iface("Iface\tDestination\n"), None);
}

#[test]
fn mdns_helpers_format_id_prefix_and_sanitize_name() {
    assert_eq!(
        device_id_prefix("550e8400-e29b-41d4-a716-446655440000"),
        "550e8400e29b"
    );
    assert_eq!(sanitize_mdns_name("  "), "Folio Pulse");
    assert_eq!(
        sanitize_mdns_name("My\nWorkstation\t123456789012345678901234567890").len(),
        32
    );
}

#[test]
fn qr_image_builder_renders_quiet_zone_and_rejects_empty_payload() {
    assert!(build_qr_color_image("   ").is_err());

    let uri = "foliopulse://pair?v=1&id=550e8400-e29b-41d4-a716-446655440000&fp=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa&tok=0123456789abcdef0123456789abcdef&port=47832&ips=192.168.1.42&name=Desktop";
    let img = build_qr_color_image(uri).expect("QR render");
    assert_eq!(img.size[0], img.size[1]);
    let n = img.size[0];
    assert!(n > 29);
    // Quiet zone border pixels must be crisp white for dark-theme camera readability.
    assert_eq!(img.pixels[0], Color32::WHITE);
    assert_eq!(img.pixels[n - 1], Color32::WHITE);
    assert_eq!(img.pixels[(n - 1) * n], Color32::WHITE);
    assert!(img.pixels.contains(&Color32::BLACK));
}

#[test]
fn sync_modal_state_defaults_api_key_sharing_off_and_formats_reports() {
    let mut state = SyncModalState {
        include_api_keys: true,
        ..Default::default()
    };
    state.open_with(&AppSettings::default());
    assert!(!state.include_api_keys);

    state.switch_tab(crate::ui::views::sync_modal::SyncModalTab::Pair);
    state.set_armed_pairing(
        None,
        "foliopulse://pair?v=1".into(),
        Instant::now() + Duration::from_secs(120),
        false,
        IpAddr::V4(Ipv4Addr::new(192, 168, 1, 42)),
        47832,
    );
    assert!(state.has_active_pairing());
    // Switching away from Pair tab disarms active pairing immediately.
    assert!(state.switch_tab(crate::ui::views::sync_modal::SyncModalTab::Devices));
    assert!(!state.has_active_pairing());

    // Closing modal while armed also disarms immediately.
    state.switch_tab(crate::ui::views::sync_modal::SyncModalTab::Pair);
    state.set_armed_pairing(
        None,
        "foliopulse://pair?v=1".into(),
        Instant::now() + Duration::from_secs(120),
        true,
        IpAddr::V4(Ipv4Addr::new(192, 168, 1, 42)),
        47832,
    );
    assert!(state.close());
    assert!(!state.open);
    assert!(!state.has_active_pairing());

    assert_eq!(
        short_fingerprint("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"),
        "01234567…89ABCDEF"
    );

    let empty_report = SyncReport {
        peer_device_id: "p1".into(),
        peer_name: "Pixel".into(),
        pushed: ApplyCounts::default(),
        pulled: ApplyCounts::default(),
    };
    assert!(format_sync_report_summary(&empty_report).contains("already up to date"));

    let pulled = ApplyCounts {
        inserted: 2,
        ..Default::default()
    };
    let active_report = SyncReport {
        peer_device_id: "p1".into(),
        peer_name: "Pixel".into(),
        pushed: ApplyCounts::default(),
        pulled,
    };
    assert!(format_sync_report_summary(&active_report).contains("pulled 2"));
}

#[test]
fn purchase_modal_bitcoin_tab_fixes_btc_identity_and_preserves_editable_labels() {
    use crate::ui::views::purchase_modal::{AssetSourceTab, PurchaseModalState};
    use folio_pulse_core::domain::asset::{Asset, AssetType};

    let mut modal = PurchaseModalState::default();
    modal.open_fresh();
    modal.source_tab = AssetSourceTab::Bitcoin;
    modal.bitcoin_name = "Bitcoin Cold Storage".into();
    modal.bitcoin_category = "Store of Value".into();

    let built = modal.build_asset().expect("valid Bitcoin asset");
    assert_eq!(built.id, "BTC");
    assert_eq!(built.ticker, "BTC");
    assert_eq!(built.coingecko_id.as_deref(), Some("bitcoin"));
    assert_eq!(built.asset_type, AssetType::Bitcoin);
    assert_eq!(built.name, "Bitcoin Cold Storage");
    assert_eq!(built.category, "Store of Value");

    // Blank inputs fall back cleanly to "Bitcoin"
    modal.bitcoin_name = "   ".into();
    modal.bitcoin_category.clear();
    assert_eq!(modal.build_asset().unwrap(), Asset::bitcoin());

    // Selecting existing Bitcoin asset activates Bitcoin tab
    modal.open_for_asset(&built);
    assert_eq!(modal.source_tab, AssetSourceTab::Bitcoin);
    assert_eq!(modal.bitcoin_name, "Bitcoin Cold Storage");
    assert_eq!(modal.bitcoin_category, "Store of Value");
}
