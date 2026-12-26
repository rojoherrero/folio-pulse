use folio_pulse_core::sync::SyncError;
use folio_pulse_core::sync::cert::generate_device_identity;
use folio_pulse_core::sync::hlc::{
    HlcTimestamp, MAX_CLOCK_DRIFT_MS, new_uuid_v4, new_uuid_v7, receive_hlc, tick_hlc,
};
use folio_pulse_core::sync::lan_guard::{LanEndpoint, LanPolicy, verify_lan_ip};
use folio_pulse_core::sync::pairing::{PairingSession, parse_pairing_uri};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::time::Duration;

#[test]
fn hlc_ticks_are_strictly_monotonic_even_when_wall_clock_stalls_or_regresses() {
    let dev = "a1b2c3d4-0000-4000-8000-000000000001";
    let t1 = tick_hlc("", dev, 1_766_770_800_000).unwrap();
    let t2 = tick_hlc(&t1, dev, 1_766_770_800_000).unwrap();
    let t3 = tick_hlc(&t2, dev, 1_766_770_700_000).unwrap(); // clock moved backwards
    let t4 = tick_hlc(&t3, dev, 1_766_770_800_500).unwrap();

    assert!(t1 < t2);
    assert!(t2 < t3);
    assert!(t3 < t4);
    assert_eq!(HlcTimestamp::parse(&t1).unwrap().format_canonical(), t1);
}

#[test]
fn hlc_receive_advances_causally_and_rejects_excessive_future_drift() {
    let dev_a = "aaaaaaaa-0000-4000-8000-000000000001";
    let dev_b = "bbbbbbbb-0000-4000-8000-000000000002";
    let now = 1_766_770_800_000_u64;

    let local = tick_hlc("", dev_a, now).unwrap();
    let remote = tick_hlc("", dev_b, now + 10_000).unwrap();
    let merged = receive_hlc(&local, &remote, dev_a, now).unwrap();
    assert!(merged > remote);
    assert!(merged > local);

    let far_future = tick_hlc("", dev_b, now + (MAX_CLOCK_DRIFT_MS as u64) + 60_000).unwrap();
    let err = receive_hlc(&local, &far_future, dev_a, now).unwrap_err();
    assert!(matches!(err, SyncError::ClockSkewTooLarge { .. }));
}

#[test]
fn uuid_v4_and_v7_format_and_ordering() {
    let u4_a = new_uuid_v4();
    let u4_b = new_uuid_v4();
    assert_eq!(u4_a.len(), 36);
    assert_ne!(u4_a, u4_b);
    assert_eq!(u4_a.chars().nth(14), Some('4'));

    let u7_earlier = new_uuid_v7(1_766_770_800_000);
    let u7_later = new_uuid_v7(1_766_770_800_500);
    assert_eq!(u7_earlier.len(), 36);
    assert_eq!(u7_earlier.chars().nth(14), Some('7'));
    assert!(u7_earlier < u7_later);
}

#[test]
fn lan_guard_allows_only_private_and_link_local_subnets_under_strict_policy() {
    let allowed = [
        IpAddr::V4(Ipv4Addr::new(10, 0, 0, 5)),
        IpAddr::V4(Ipv4Addr::new(172, 16, 12, 34)),
        IpAddr::V4(Ipv4Addr::new(192, 168, 1, 42)),
        IpAddr::V4(Ipv4Addr::new(169, 254, 10, 20)),
        IpAddr::V6("fd12:3456:789a::1".parse::<Ipv6Addr>().unwrap()),
        IpAddr::V6("fe80::1".parse::<Ipv6Addr>().unwrap()),
    ];
    for ip in allowed {
        assert!(
            verify_lan_ip(ip, LanPolicy::StrictLanOnly).is_ok(),
            "expected {ip} to be allowed"
        );
    }

    let rejected_strict = [
        IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8)),
        IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1)),
        IpAddr::V4(Ipv4Addr::new(203, 0, 113, 10)),
        IpAddr::V4(Ipv4Addr::new(0, 0, 0, 0)),
        IpAddr::V4(Ipv4Addr::new(255, 255, 255, 255)),
        IpAddr::V4(Ipv4Addr::new(224, 0, 0, 251)),
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        IpAddr::V6(Ipv6Addr::LOCALHOST),
        IpAddr::V6(Ipv6Addr::UNSPECIFIED),
        IpAddr::V6("2001:4860:4860::8888".parse::<Ipv6Addr>().unwrap()),
        IpAddr::V6("::ffff:8.8.8.8".parse::<Ipv6Addr>().unwrap()),
    ];
    for ip in rejected_strict {
        assert!(
            verify_lan_ip(ip, LanPolicy::StrictLanOnly).is_err(),
            "expected {ip} to be rejected under StrictLanOnly"
        );
    }

    // Loopback allowed ONLY under AllowLoopbackForTests; public IPs STILL rejected.
    assert!(verify_lan_ip(IpAddr::V4(Ipv4Addr::LOCALHOST), LanPolicy::AllowLoopbackForTests).is_ok());
    assert!(verify_lan_ip(IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8)), LanPolicy::AllowLoopbackForTests).is_err());

    // Hostnames are never accepted by LanEndpoint (zero DNS resolution).
    assert!(LanEndpoint::parse_ip("example.com", 47832, LanPolicy::StrictLanOnly).is_err());
}

#[test]
fn pairing_qr_uri_roundtrips_and_rejects_public_ips() {
    let identity = generate_device_identity("Linux Desktop").unwrap();
    let session = PairingSession::start(
        &identity,
        vec![IpAddr::V4(Ipv4Addr::new(192, 168, 1, 42))],
        47832,
        false,
        Duration::from_secs(120),
        LanPolicy::StrictLanOnly,
    )
    .unwrap();

    let uri = session.qr_uri();
    let parsed = parse_pairing_uri(&uri, LanPolicy::StrictLanOnly).unwrap();
    assert_eq!(parsed.device_id, identity.device_id);
    assert_eq!(parsed.cert_sha256, identity.cert_sha256);
    assert_eq!(parsed.port, 47832);
    assert_eq!(parsed.device_name, "Linux Desktop");
    assert_eq!(
        parsed.lan_ips,
        vec![IpAddr::V4(Ipv4Addr::new(192, 168, 1, 42))]
    );

    // Tampering with the URI to point at a public IP must fail LanGuard.
    let wan_uri = uri.replace("192.168.1.42", "8.8.8.8");
    assert!(matches!(
        parse_pairing_uri(&wan_uri, LanPolicy::StrictLanOnly),
        Err(SyncError::NonLanAddress { .. })
    ));

    // Single-use token consumption rejects replay.
    assert!(!session.verify_and_consume(&parsed.pairing_token).unwrap());
    assert!(session.verify_and_consume(&parsed.pairing_token).is_err());
}

#[test]
fn pairing_uri_and_hlc_error_branches_and_frame_validation() {
    use folio_pulse_core::sync::protocol::{
        ApplyCounts, DeltaBatchPayload, SyncFrame, read_frame, write_frame,
    };

    // Invalid HLC strings
    assert!(HlcTimestamp::parse("bad").is_err());
    assert!(HlcTimestamp::parse("1234567890123-0000-zzzzzzzz").is_err());
    assert!(HlcTimestamp::parse("notanumber123-0000-abcdef01").is_err());

    // Invalid PairingSession arguments
    let id = generate_device_identity("  ").unwrap();
    assert_eq!(id.device_name, "Folio Pulse Device");
    assert!(
        PairingSession::start(
            &id,
            vec![],
            47832,
            false,
            Duration::from_secs(60),
            LanPolicy::StrictLanOnly
        )
        .is_err()
    );
    assert!(
        PairingSession::start(
            &id,
            vec![IpAddr::V4(Ipv4Addr::new(192, 168, 1, 10))],
            0,
            false,
            Duration::from_secs(60),
            LanPolicy::StrictLanOnly
        )
        .is_err()
    );

    // Expired pairing session and wrong token rejected
    let expired = PairingSession::start(
        &id,
        vec![IpAddr::V4(Ipv4Addr::new(192, 168, 1, 10))],
        47832,
        false,
        Duration::from_nanos(1),
        LanPolicy::StrictLanOnly,
    )
    .unwrap();
    std::thread::sleep(Duration::from_millis(2));
    assert!(!expired.is_active());
    assert!(expired.verify_and_consume(&expired.qr_payload().pairing_token).is_err());

    let active = PairingSession::start(
        &id,
        vec![IpAddr::V4(Ipv4Addr::new(192, 168, 1, 10))],
        47832,
        true,
        Duration::from_secs(60),
        LanPolicy::StrictLanOnly,
    )
    .unwrap();
    assert!(active.verify_and_consume("wrong_token").is_err());

    // Malformed pairing URIs
    assert!(parse_pairing_uri("https://example.com", LanPolicy::StrictLanOnly).is_err());
    assert!(parse_pairing_uri("foliopulse://pair?v=99", LanPolicy::StrictLanOnly).is_err());
    assert!(
        parse_pairing_uri("foliopulse://pair?v=1&id=abc&name=%2", LanPolicy::StrictLanOnly)
            .is_err()
    );
    assert!(
        parse_pairing_uri(
            "foliopulse://pair?v=1&id=abc&fp=bad&tok=short&port=0",
            LanPolicy::StrictLanOnly
        )
        .is_err()
    );

    // Wire framing roundtrip & invalid frame length rejection
    let mut buf = Vec::new();
    let frame = SyncFrame::DeltaBatch(DeltaBatchPayload {
        batch_seq: 1,
        is_final: true,
        ..Default::default()
    });
    write_frame(&mut buf, &frame).unwrap();
    let decoded = read_frame(&mut buf.as_slice()).unwrap();
    assert_eq!(decoded, frame);

    let zero_len = [0u8, 0, 0, 0];
    assert!(read_frame(&mut zero_len.as_slice()).is_err());
    let huge_len = (10_000_000u32).to_be_bytes();
    assert!(read_frame(&mut huge_len.as_slice()).is_err());

    let mut counts = ApplyCounts {
        inserted: 2,
        updated: 1,
        tombstoned: 1,
        ignored: 3,
        resurrected_assets: 1,
        quotes_updated: 2,
        history_updated: 4,
    };
    counts.add_assign(&ApplyCounts {
        inserted: 1,
        ..Default::default()
    });
    assert_eq!(counts.total_applied(), 12);
}

#[test]
fn mutation_killing_hlc_uuid_cert_merge_protocol_and_pairing_boundaries() {
    use folio_pulse_core::sync::hlc::device_node_prefix;
    use folio_pulse_core::sync::merge::{
        MergeDecision, decide_lww, effective_hlc, should_accept_price_timestamp,
        should_resurrect_asset_for_live_tx,
    };
    use folio_pulse_core::sync::protocol::{
        ApplyCounts, DeltaBatchPayload, MAX_FRAME_BYTES, SyncAsset, SyncDcaPlan, SyncErrorCode,
        SyncFrame, SyncPricePoint, SyncQuote, SyncTransaction, read_frame, write_frame,
    };

    // 1. Constants & HLC parse / overflow / receive_hlc all branches
    assert_eq!(MAX_CLOCK_DRIFT_MS, 300_000);
    assert_eq!(MAX_FRAME_BYTES, 4 * 1024 * 1024);

    assert!(HlcTimestamp::parse("123-0000-abcdef01").is_err());
    assert!(HlcTimestamp::parse("1234567890123-00-abcdef01").is_err());
    assert!(HlcTimestamp::parse("1234567890123-0000-abcd").is_err());
    assert!(HlcTimestamp::parse("1234567890123-0000-abcdef01-extra").is_err());

    assert_eq!(device_node_prefix("ab"), "ab000000");
    assert_eq!(device_node_prefix("a1b2c3d4-9999"), "a1b2c3d4");

    // Logical counter overflow at u16::MAX rolls physical_ms forward by 1
    let max_logical = "1766770800000-ffff-a1b2c3d4";
    let rolled = tick_hlc(max_logical, "a1b2c3d4", 1_766_770_800_000).unwrap();
    assert_eq!(rolled, "1766770800001-0000-a1b2c3d4");

    let dev = "a1b2c3d4-0000-4000-8000-000000000001";
    let now = 1_766_770_800_000_u64;
    // Exact drift boundary == MAX_CLOCK_DRIFT_MS succeeds; +1 fails
    let exact_boundary = HlcTimestamp {
        physical_ms: now + (MAX_CLOCK_DRIFT_MS as u64),
        logical: 0,
        node_prefix: "bbbbbbbb".into(),
    }
    .format_canonical();
    assert!(receive_hlc("", &exact_boundary, dev, now).is_ok());
    let over_boundary = HlcTimestamp {
        physical_ms: now + (MAX_CLOCK_DRIFT_MS as u64) + 1,
        logical: 0,
        node_prefix: "bbbbbbbb".into(),
    }
    .format_canonical();
    assert!(receive_hlc("", &over_boundary, dev, now).is_err());

    // All 4 receive_hlc logical counter cases:
    // (a) now_ms strictly greatest -> logical = 0
    let r_now = receive_hlc(
        "1766770700000-0005-a1b2c3d4",
        "1766770750000-0009-bbbbbbbb",
        dev,
        now,
    )
    .unwrap();
    assert_eq!(r_now, "1766770800000-0000-a1b2c3d4");

    // (b) local == remote > now -> max(local, remote) + 1
    let r_tie = receive_hlc(
        "1766770900000-0004-a1b2c3d4",
        "1766770900000-000a-bbbbbbbb",
        dev,
        now,
    )
    .unwrap();
    assert_eq!(r_tie, "1766770900000-000b-a1b2c3d4");

    // (c) local > remote && local > now -> local + 1
    let r_local = receive_hlc(
        "1766770950000-0007-a1b2c3d4",
        "1766770850000-000f-bbbbbbbb",
        dev,
        now,
    )
    .unwrap();
    assert_eq!(r_local, "1766770950000-0008-a1b2c3d4");

    // (d) remote > local && remote > now -> remote + 1
    let r_remote = receive_hlc(
        "1766770850000-000f-a1b2c3d4",
        "1766770960000-0003-bbbbbbbb",
        dev,
        now,
    )
    .unwrap();
    assert_eq!(r_remote, "1766770960000-0004-a1b2c3d4");

    // 2. Exact RFC 9562 UUIDv4 & UUIDv7 bit layout verification
    for _ in 0..24 {
        let u4 = new_uuid_v4();
        assert_eq!(u4.chars().nth(14), Some('4'));
        assert!(matches!(u4.chars().nth(19), Some('8' | '9' | 'a' | 'b')));
    }
    let test_ts: u64 = 0x019b_5d4a_2c3e;
    for _ in 0..24 {
        let u7 = new_uuid_v7(test_ts);
        let hex_ts = format!("{}{}", &u7[0..8], &u7[9..13]);
        assert_eq!(u64::from_str_radix(&hex_ts, 16).unwrap(), test_ts);
        assert_eq!(u7.chars().nth(14), Some('7'));
        assert!(matches!(u7.chars().nth(19), Some('8' | '9' | 'a' | 'b')));
    }

    // 3. Cert X.509 extensions OIDs present in DER
    let cert_id = generate_device_identity("CertTest").unwrap();
    assert!(cert_id.cert_der.windows(3).any(|w| w == [0x55, 0x1d, 0x13])); // BasicConstraints
    assert!(cert_id.cert_der.windows(3).any(|w| w == [0x55, 0x1d, 0x0f])); // KeyUsage
    assert!(cert_id.cert_der.windows(3).any(|w| w == [0x55, 0x1d, 0x25])); // EKU

    // 4. LanEndpoint::port() accessor
    let ep = LanEndpoint::parse_ip("192.168.1.42", 47832, LanPolicy::StrictLanOnly).unwrap();
    assert_eq!(ep.port(), 47832);
    assert_eq!(ep.ip(), IpAddr::V4(Ipv4Addr::new(192, 168, 1, 42)));

    // 5. Merge pure functions (all boundary cases)
    assert_eq!(effective_hlc("200", None), "200");
    assert_eq!(effective_hlc("200", Some("100")), "200");
    assert_eq!(effective_hlc("200", Some("200")), "200");
    assert_eq!(effective_hlc("200", Some("300")), "300");

    assert_eq!(
        decide_lww(Some("200"), None, "200", None),
        MergeDecision::KeepLocal
    );
    assert_eq!(
        decide_lww(Some("200"), None, "201", None),
        MergeDecision::AcceptRemote
    );
    assert_eq!(
        decide_lww(Some("200"), Some("300"), "250", None),
        MergeDecision::KeepLocal
    );

    assert!(!should_resurrect_asset_for_live_tx(Some("200"), "300", Some("300")));
    assert!(!should_resurrect_asset_for_live_tx(None, "300", None));
    assert!(!should_resurrect_asset_for_live_tx(Some("200"), "200", None));
    assert!(!should_resurrect_asset_for_live_tx(Some("200"), "150", None));
    assert!(should_resurrect_asset_for_live_tx(Some("200"), "201", None));

    // Timezone-aware RFC3339 comparison where lexical order disagrees with instant order:
    // 12:00+02:00 == 10:00Z < 11:00Z (even though "12" > "11" lexically!)
    assert!(should_accept_price_timestamp(
        Some("2026-12-26T12:00:00+02:00"),
        "2026-12-26T11:00:00Z"
    ));
    assert!(!should_accept_price_timestamp(
        Some("2026-12-26T11:00:00Z"),
        "2026-12-26T11:00:00Z"
    ));
    // Non-RFC3339 fallback comparison
    assert!(should_accept_price_timestamp(Some("alpha"), "beta"));
    assert!(!should_accept_price_timestamp(Some("beta"), "beta"));
    assert!(!should_accept_price_timestamp(Some("beta"), "alpha"));

    // 6. Pairing URI edge cases (blank name, non-hex 64-char fp, same-length wrong token)
    let session = PairingSession::start(
        &cert_id,
        vec![IpAddr::V4(Ipv4Addr::new(192, 168, 1, 5))],
        47832,
        false,
        Duration::from_secs(60),
        LanPolicy::StrictLanOnly,
    )
    .unwrap();
    let tok = session.qr_payload().pairing_token.clone();
    let mut wrong_same_len = tok.clone();
    let replacement = if wrong_same_len.starts_with('A') { 'B' } else { 'A' };
    wrong_same_len.replace_range(0..1, &replacement.to_string());
    assert_eq!(wrong_same_len.len(), tok.len());
    assert!(session.verify_and_consume(&wrong_same_len).is_err());

    let blank_name_uri = format!(
        "foliopulse://pair?v=1&id={}&fp={}&tok={}&port=47832&ips=192.168.1.5&name=%20%20",
        cert_id.device_id, cert_id.cert_sha256, tok
    );
    let parsed_blank = parse_pairing_uri(&blank_name_uri, LanPolicy::StrictLanOnly).unwrap();
    assert_eq!(parsed_blank.device_name, "Desktop");

    let non_hex_fp_uri = format!(
        "foliopulse://pair?v=1&id={}&fp={}&tok={}&port=47832&ips=192.168.1.5",
        cert_id.device_id,
        "g".repeat(64),
        tok
    );
    assert!(parse_pairing_uri(&non_hex_fp_uri, LanPolicy::StrictLanOnly).is_err());

    // 7. Protocol ApplyCounts::add_assign, record_count, and oversize write_frame / read_frame
    let mut c1 = ApplyCounts {
        inserted: 1,
        updated: 2,
        tombstoned: 3,
        ignored: 4,
        resurrected_assets: 5,
        quotes_updated: 6,
        history_updated: 7,
    };
    c1.add_assign(&ApplyCounts {
        inserted: 10,
        updated: 20,
        tombstoned: 30,
        ignored: 40,
        resurrected_assets: 50,
        quotes_updated: 60,
        history_updated: 70,
    });
    assert_eq!(c1.inserted, 11);
    assert_eq!(c1.updated, 22);
    assert_eq!(c1.tombstoned, 33);
    assert_eq!(c1.ignored, 44);
    assert_eq!(c1.resurrected_assets, 55);
    assert_eq!(c1.quotes_updated, 66);
    assert_eq!(c1.history_updated, 77);

    let dummy_asset = SyncAsset {
        id: "A".into(),
        name: "A".into(),
        isin: None,
        ticker: "A".into(),
        exchange: "X".into(),
        coingecko_id: None,
        asset_type: "ETF".into(),
        category: String::new(),
        ter_pct: None,
        updated_hlc: "1".into(),
        deleted_hlc: None,
        origin_device_id: "d".into(),
    };
    let dummy_tx = SyncTransaction {
        sync_id: "t".into(),
        asset_id: "A".into(),
        kind: "BUY".into(),
        date: "2026-01-01".into(),
        quantity: 1.0,
        unit_price_eur: 1.0,
        fee_eur: 0.0,
        notes: String::new(),
        updated_hlc: "1".into(),
        deleted_hlc: None,
        origin_device_id: "d".into(),
    };
    let dummy_dca = SyncDcaPlan {
        asset_id: "A".into(),
        enabled: true,
        frequency: "MONTHLY".into(),
        day_of_month: 1,
        weekday: 0,
        anchor_date: "2026-01-01".into(),
        amount_eur: None,
        roll_to_next_business_day: true,
        updated_hlc: "1".into(),
        deleted_hlc: None,
        origin_device_id: "d".into(),
    };
    let dummy_pt = SyncPricePoint {
        asset_id: "A".into(),
        date: "2026-01-01".into(),
        price_eur: 1.0,
        fetched_at: "2026-01-01T00:00:00Z".into(),
    };
    let dummy_q = SyncQuote {
        asset_id: "A".into(),
        price_eur: 1.0,
        prev_close_eur: None,
        change_24h_pct: None,
        fetched_at: "2026-01-01T00:00:00Z".into(),
    };
    let batch = DeltaBatchPayload {
        assets: vec![dummy_asset],
        transactions: vec![dummy_tx.clone(), dummy_tx],
        dca_plans: vec![dummy_dca.clone(), dummy_dca.clone(), dummy_dca],
        price_history: vec![
            dummy_pt.clone(),
            dummy_pt.clone(),
            dummy_pt.clone(),
            dummy_pt,
        ],
        quote_cache: vec![
            dummy_q.clone(),
            dummy_q.clone(),
            dummy_q.clone(),
            dummy_q.clone(),
            dummy_q,
        ],
        ..Default::default()
    };
    assert_eq!(batch.record_count(), 15);

    // Oversize write_frame rejected; exact MAX_FRAME_BYTES + 1 rejected by read_frame
    let huge_frame = SyncFrame::Error {
        code: SyncErrorCode::ProtocolError,
        message: "x".repeat(MAX_FRAME_BYTES + 16),
    };
    let mut out = Vec::new();
    assert!(write_frame(&mut out, &huge_frame).is_err());

    let over_max_len = ((MAX_FRAME_BYTES as u32) + 1).to_be_bytes();
    assert!(read_frame(&mut over_max_len.as_slice()).is_err());
}
