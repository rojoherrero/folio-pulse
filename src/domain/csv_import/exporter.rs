use crate::domain::asset::Asset;
use crate::domain::transaction::Transaction;
use std::collections::HashMap;

pub const TEMPLATE_CSV: &str = "\
date,asset,kind,quantity,unit_price_eur,fee_eur,notes
2026-01-15,IE00B4L5Y983,BUY,5.0,104.25,0,Monthly ETF buy
2026-01-15,BTC,BUY,0.005,82000.00,1.50,Monthly BTC buy
";

/// Exports existing transactions in canonical Folio Pulse CSV format for backup / round-trip.
pub fn export_transactions_csv(
    transactions: &[Transaction],
    assets: &[Asset],
) -> Result<String, String> {
    let asset_map: HashMap<&str, &Asset> = assets.iter().map(|a| (a.id.as_str(), a)).collect();

    let mut sorted: Vec<&Transaction> = transactions.iter().collect();
    sorted.sort_by_key(|tx| (tx.date, tx.id));

    let mut wtr = csv::Writer::from_writer(Vec::new());
    wtr.write_record([
        "date",
        "asset",
        "kind",
        "quantity",
        "unit_price_eur",
        "fee_eur",
        "notes",
    ])
    .map_err(|e| format!("CSV write header error: {e}"))?;

    for tx in sorted {
        let asset_col = asset_map
            .get(tx.asset_id.as_str())
            .and_then(|a| a.isin.as_deref())
            .unwrap_or(&tx.asset_id);
        wtr.write_record([
            tx.date.format("%Y-%m-%d").to_string(),
            asset_col.to_string(),
            tx.kind.as_str().to_string(),
            format!("{}", tx.quantity),
            format!("{:.6}", tx.unit_price_eur),
            format!("{:.4}", tx.fee_eur),
            tx.notes.clone(),
        ])
        .map_err(|e| format!("CSV write row error: {e}"))?;
    }

    let bytes = wtr
        .into_inner()
        .map_err(|e| format!("CSV flush error: {e}"))?;
    String::from_utf8(bytes).map_err(|e| format!("UTF-8 encode error: {e}"))
}
