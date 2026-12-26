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
