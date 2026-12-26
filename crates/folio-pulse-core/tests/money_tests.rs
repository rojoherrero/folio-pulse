use folio_pulse_core::domain::money::{
    format_eur, format_quantity, format_signed_eur, format_signed_pct, is_valid_isin_format,
};

#[test]
fn formats_eur_and_percentages() {
    assert_eq!(format_eur(0.0), "€0.00");
    assert_eq!(format_eur(12450.75), "€12,450.75");
    assert_eq!(format_eur(-98.4), "-€98.40");
    assert_eq!(format_signed_eur(1500.5), "+€1,500.50");
    assert_eq!(format_signed_eur(-12.34), "-€12.34");
    assert_eq!(format_signed_pct(5.126), "+5.13%");
    assert_eq!(format_signed_pct(-0.45), "-0.45%");
}

#[test]
fn validates_isin_format() {
    assert!(is_valid_isin_format("IE00B4L5Y983"));
    assert!(is_valid_isin_format("LU0290358497"));
    assert!(is_valid_isin_format("DE000A0S9GB0"));
    assert!(!is_valid_isin_format("BTC"));
    assert!(!is_valid_isin_format("123456789012"));
}

#[test]
fn formats_quantities_compactly() {
    assert_eq!(format_quantity(10.0), "10");
    assert_eq!(format_quantity(0.025), "0.025");
    assert_eq!(format_quantity(12.3450), "12.345");
}
