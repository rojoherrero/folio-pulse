use super::*;
use crate::domain::transaction::{Transaction, TransactionKind};
use chrono::NaiveDate;

#[test]
fn parses_standard_template_and_detects_duplicates() {
    let table = parse_raw_csv(TEMPLATE_CSV).unwrap();
    assert_eq!(table.delimiter, b',');
    let mapping = ColumnMapping::auto_detect(&table.headers);
    assert!(mapping.has_required_columns());

    let existing_txs = vec![Transaction {
        id: 1,
        asset_id: "IE00B4L5Y983".into(),
        kind: TransactionKind::Buy,
        date: NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
        quantity: 5.0,
        unit_price_eur: 104.25,
        fee_eur: 0.0,
        notes: "Monthly ETF buy".into(),
    }];

    let rows = evaluate_csv_rows(&table, &mapping, &[], &existing_txs);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].status, CsvRowStatus::Duplicate);
    assert!(!rows[0].selected);
    assert_eq!(rows[1].status, CsvRowStatus::Ready);
    assert!(rows[1].selected);
    assert_eq!(rows[1].asset_id, "BTC");
}

#[test]
fn parses_spanish_semicolon_excel_csv() {
    let csv_data = "\u{feff}Fecha;ISIN;Operacion;Cantidad;Precio;Comision;Concepto\n\
        15/03/2026;IE00B4L5Y983;Compra;4,5;102,40 €;1,20;Aportacion mensual\n\
        20/03/2026;BTC;Compra;0,01;81.500,50;0;\n";

    let table = parse_raw_csv(csv_data).unwrap();
    assert_eq!(table.delimiter, b';');
    let mapping = ColumnMapping::auto_detect(&table.headers);
    assert!(mapping.has_required_columns());

    let rows = evaluate_csv_rows(&table, &mapping, &[], &[]);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].status, CsvRowStatus::Ready);
    assert_eq!(
        rows[0].date,
        Some(NaiveDate::from_ymd_opt(2026, 3, 15).unwrap())
    );
    assert!((rows[0].quantity.unwrap() - 4.5).abs() < 1e-6);
    assert!((rows[0].unit_price_eur.unwrap() - 102.4).abs() < 1e-6);
    assert!((rows[0].fee_eur - 1.2).abs() < 1e-6);

    assert_eq!(rows[1].status, CsvRowStatus::Ready);
    assert!((rows[1].unit_price_eur.unwrap() - 81_500.5).abs() < 1e-6);
}

#[test]
fn flags_invalid_rows_without_failing_valid_ones() {
    let csv_data = "date,asset,quantity,unit_price_eur\n\
        2026-04-01,IE00B4L5Y983,2,100\n\
        not-a-date,BTC,-5,abc\n";

    let table = parse_raw_csv(csv_data).unwrap();
    let mapping = ColumnMapping::auto_detect(&table.headers);
    let rows = evaluate_csv_rows(&table, &mapping, &[], &[]);
    assert_eq!(rows[0].status, CsvRowStatus::Ready);
    assert!(rows[1].status.is_error());
    assert!(!rows[1].selected);
}

#[test]
fn export_and_reimport_roundtrip_is_lossless() {
    let assets = vec![placeholder_asset("IE00B4L5Y983"), placeholder_asset("BTC")];
    let txs = vec![
        Transaction {
            id: 1,
            asset_id: "IE00B4L5Y983".into(),
            kind: TransactionKind::Buy,
            date: NaiveDate::from_ymd_opt(2026, 2, 10).unwrap(),
            quantity: 3.25,
            unit_price_eur: 105.5,
            fee_eur: 1.0,
            notes: "Test note".into(),
        },
        Transaction {
            id: 2,
            asset_id: "BTC".into(),
            kind: TransactionKind::Sell,
            date: NaiveDate::from_ymd_opt(2026, 2, 12).unwrap(),
            quantity: 0.002,
            unit_price_eur: 85000.0,
            fee_eur: 0.5,
            notes: String::new(),
        },
    ];

    let exported = export_transactions_csv(&txs, &assets).unwrap();
    let table = parse_raw_csv(&exported).unwrap();
    let mapping = ColumnMapping::auto_detect(&table.headers);
    let reimported = evaluate_csv_rows(&table, &mapping, &assets, &txs);

    assert_eq!(reimported.len(), 2);
    assert_eq!(reimported[0].status, CsvRowStatus::Duplicate);
    assert_eq!(reimported[1].status, CsvRowStatus::Duplicate);
}

#[test]
fn normalizes_xbt_to_btc_and_rejects_altcoins() {
    let csv_data = "date,asset,quantity,unit_price_eur\n\
        2026-04-01,xbt,0.01,85000\n\
        2026-04-02,Bitcoin,0.02,86000\n\
        2026-04-03,ETH,1.5,2500\n\
        2026-04-04,SOL,10,150\n";

    let table = parse_raw_csv(csv_data).unwrap();
    let mapping = ColumnMapping::auto_detect(&table.headers);
    let rows = evaluate_csv_rows(&table, &mapping, &[], &[]);

    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0].status, CsvRowStatus::Ready);
    assert_eq!(rows[0].asset_id, "BTC");
    assert!(rows[0].selected);

    assert_eq!(rows[1].status, CsvRowStatus::Ready);
    assert_eq!(rows[1].asset_id, "BTC");
    assert!(rows[1].selected);

    match &rows[2].status {
        CsvRowStatus::Error(msg) => assert!(msg.contains("Unsupported asset 'ETH'")),
        other => panic!("expected Error for ETH, got {other:?}"),
    }
    assert!(!rows[2].selected);

    match &rows[3].status {
        CsvRowStatus::Error(msg) => assert!(msg.contains("Unsupported asset 'SOL'")),
        other => panic!("expected Error for SOL, got {other:?}"),
    }
    assert!(!rows[3].selected);

    // Existing legacy asset in DB is still accepted by evaluator
    let legacy_existing = vec![crate::domain::asset::Asset {
        id: "LEGACY1".into(),
        name: "Legacy".into(),
        isin: None,
        ticker: "LEGACY1".into(),
        exchange: "Europe".into(),
        coingecko_id: None,
        asset_type: crate::domain::asset::AssetType::Etf,
        category: "European ETF".into(),
        ter_pct: None,
    }];
    let legacy_csv = "date,asset,quantity,unit_price_eur\n2026-04-05,LEGACY1,1,50\n";
    let legacy_table = parse_raw_csv(legacy_csv).unwrap();
    let legacy_mapping = ColumnMapping::auto_detect(&legacy_table.headers);
    let legacy_rows = evaluate_csv_rows(&legacy_table, &legacy_mapping, &legacy_existing, &[]);
    assert_eq!(legacy_rows[0].status, CsvRowStatus::Ready);
    assert!(!legacy_rows[0].is_new_asset);
}

#[test]
fn placeholder_asset_handles_isin_bitcoin_and_fallback() {
    let etf = placeholder_asset("ie00b4l5y983");
    assert_eq!(etf.id, "IE00B4L5Y983");
    assert_eq!(etf.isin.as_deref(), Some("IE00B4L5Y983"));
    assert_eq!(etf.asset_type, crate::domain::asset::AssetType::Etf);

    let btc = placeholder_asset("xbt");
    assert_eq!(btc, crate::domain::asset::Asset::bitcoin());

    let fallback = placeholder_asset("UNKNOWN");
    assert_eq!(fallback.id, "UNKNOWN");
    assert_eq!(fallback.isin, None);
    assert_eq!(fallback.asset_type, crate::domain::asset::AssetType::Etf);
    assert_eq!(fallback.coingecko_id, None);
}

#[test]
fn evaluator_row_helpers_boundaries_and_duplicate_matching() {
    let existing_txs = vec![Transaction {
        id: 1,
        asset_id: "IE00B4L5Y983".into(),
        kind: TransactionKind::Buy,
        date: NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
        quantity: 5.0,
        unit_price_eur: 100.0,
        fee_eur: 2.0,
        notes: String::new(),
    }];

    // Row 1: exact duplicate; Rows 2-6: differ by a single field each (must be Ready);
    // Rows 7-10: boundary errors (qty=0, price=0, fee=-1, empty asset).
    let csv_data = "\
date,asset,kind,quantity,unit_price_eur,fee_eur,notes
2026-01-15,IE00B4L5Y983,BUY,5.0,100.0,2.0,dup
2026-01-16,IE00B4L5Y983,BUY,5.0,100.0,2.0,diff date
2026-01-15,BTC,BUY,5.0,100.0,2.0,diff asset
2026-01-15,IE00B4L5Y983,SELL,5.0,100.0,2.0,diff kind
2026-01-15,IE00B4L5Y983,BUY,6.0,100.0,2.0,diff qty
2026-01-15,IE00B4L5Y983,BUY,5.0,101.0,2.0,diff price
2026-01-15,BTC,BUY,0,100.0,0,zero qty
2026-01-15,BTC,BUY,1.0,0,0,zero price
2026-01-15,BTC,BUY,1.0,100.0,-1.0,neg fee
2026-01-15,,BUY,1.0,100.0,0,empty asset
";
    let table = parse_raw_csv(csv_data).unwrap();
    let mapping = ColumnMapping::auto_detect(&table.headers);
    let rows = evaluate_csv_rows(&table, &mapping, &[], &existing_txs);

    assert_eq!(rows.len(), 10);
    assert_eq!(rows[0].row_number, 1);
    assert_eq!(rows[1].row_number, 2);
    assert_eq!(rows[0].status, CsvRowStatus::Duplicate);
    assert!(!rows[0].status.is_error());

    for r in &rows[1..6] {
        assert_eq!(r.status, CsvRowStatus::Ready);
        assert!(!r.status.is_error());
    }

    // Check to_new_transaction and total_eur for Buy (qty*price + fee) and Sell (qty*price - fee)
    let buy_tx = rows[1].to_new_transaction().unwrap();
    assert_eq!(buy_tx.asset_id, "IE00B4L5Y983");
    assert!((rows[1].total_eur().unwrap() - 502.0).abs() < 1e-6);

    let sell_tx = rows[3].to_new_transaction().unwrap();
    assert_eq!(sell_tx.kind, TransactionKind::Sell);
    assert!((rows[3].total_eur().unwrap() - 498.0).abs() < 1e-6);

    // Boundary validation errors
    assert!(rows[6].status.is_error());
    assert!(rows[7].status.is_error());
    assert!(rows[8].status.is_error());
    assert!(rows[9].status.is_error());
    assert!(!rows[9].is_new_asset);
}
