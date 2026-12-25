use crate::domain::asset::{Asset, AssetType};
use crate::domain::money::is_valid_isin_format;
use crate::domain::transaction::{NewTransaction, Transaction, TransactionKind};
use chrono::NaiveDate;
use std::collections::{HashMap, HashSet};

pub const TEMPLATE_CSV: &str = "\
date,asset,kind,quantity,unit_price_eur,fee_eur,notes
2026-01-15,IE00B4L5Y983,BUY,5.0,104.25,0,Monthly ETF buy
2026-01-15,BTC,BUY,0.005,82000.00,1.50,Monthly BTC buy
";

#[derive(Debug, Clone)]
pub struct RawCsvTable {
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub delimiter: u8,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ColumnMapping {
    pub date_col: Option<usize>,
    pub asset_col: Option<usize>,
    pub kind_col: Option<usize>,
    pub quantity_col: Option<usize>,
    pub unit_price_col: Option<usize>,
    pub fee_col: Option<usize>,
    pub notes_col: Option<usize>,
}

impl ColumnMapping {
    pub fn auto_detect(headers: &[String]) -> Self {
        let mut mapping = Self::default();
        for (idx, raw) in headers.iter().enumerate() {
            let norm = normalize_header(raw);
            if mapping.date_col.is_none()
                && matches!(norm.as_str(), "date" | "fecha" | "trade_date" | "tx_date")
            {
                mapping.date_col = Some(idx);
            } else if mapping.asset_col.is_none()
                && matches!(
                    norm.as_str(),
                    "asset" | "asset_id" | "isin" | "symbol" | "ticker" | "activo" | "instrument"
                )
            {
                mapping.asset_col = Some(idx);
            } else if mapping.kind_col.is_none()
                && matches!(
                    norm.as_str(),
                    "kind" | "type" | "side" | "tipo" | "operacion" | "action"
                )
            {
                mapping.kind_col = Some(idx);
            } else if mapping.quantity_col.is_none()
                && matches!(
                    norm.as_str(),
                    "quantity" | "qty" | "units" | "shares" | "cantidad" | "participaciones" | "titulos"
                )
            {
                mapping.quantity_col = Some(idx);
            } else if mapping.unit_price_col.is_none()
                && matches!(
                    norm.as_str(),
                    "unit_price_eur"
                        | "unit_price"
                        | "price_eur"
                        | "price"
                        | "precio"
                        | "precio_eur"
                        | "precio_unitario"
                )
            {
                mapping.unit_price_col = Some(idx);
            } else if mapping.fee_col.is_none()
                && matches!(
                    norm.as_str(),
                    "fee_eur" | "fee" | "fees" | "commission" | "comision" | "gastos"
                )
            {
                mapping.fee_col = Some(idx);
            } else if mapping.notes_col.is_none()
                && matches!(
                    norm.as_str(),
                    "notes" | "note" | "notas" | "memo" | "concepto" | "description" | "descripcion"
                )
            {
                mapping.notes_col = Some(idx);
            }
        }
        mapping
    }

    pub fn has_required_columns(&self) -> bool {
        self.date_col.is_some()
            && self.asset_col.is_some()
            && self.quantity_col.is_some()
            && self.unit_price_col.is_some()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CsvRowStatus {
    Ready,
    Duplicate,
    Error(String),
}

impl CsvRowStatus {
    pub fn is_error(&self) -> bool {
        matches!(self, CsvRowStatus::Error(_))
    }
}

#[derive(Debug, Clone)]
pub struct ParsedCsvRow {
    pub row_number: usize,
    pub selected: bool,
    pub status: CsvRowStatus,
    pub asset_id: String,
    pub is_new_asset: bool,
    pub kind: TransactionKind,
    pub date: Option<NaiveDate>,
    pub quantity: Option<f64>,
    pub unit_price_eur: Option<f64>,
    pub fee_eur: f64,
    pub notes: String,
}

impl ParsedCsvRow {
    pub fn to_new_transaction(&self) -> Option<NewTransaction> {
        Some(NewTransaction {
            asset_id: self.asset_id.clone(),
            kind: self.kind,
            date: self.date?,
            quantity: self.quantity?,
            unit_price_eur: self.unit_price_eur?,
            fee_eur: self.fee_eur,
            notes: self.notes.clone(),
        })
    }

    pub fn total_eur(&self) -> Option<f64> {
        let qty = self.quantity?;
        let price = self.unit_price_eur?;
        let gross = qty * price;
        Some(match self.kind {
            TransactionKind::Buy => gross + self.fee_eur,
            TransactionKind::Sell => (gross - self.fee_eur).max(0.0),
        })
    }
}

/// Parses a CSV string, auto-detecting `,` vs `;` delimiters and stripping UTF-8 BOM.
pub fn parse_raw_csv(content: &str) -> Result<RawCsvTable, String> {
    let cleaned = content.strip_prefix('\u{feff}').unwrap_or(content);
    let first_line = cleaned
        .lines()
        .find(|line| !line.trim().is_empty())
        .ok_or_else(|| "CSV file is empty.".to_string())?;

    let delimiter = detect_delimiter(first_line);

    let mut reader = csv::ReaderBuilder::new()
        .delimiter(delimiter)
        .flexible(true)
        .trim(csv::Trim::All)
        .from_reader(cleaned.as_bytes());

    let headers: Vec<String> = reader
        .headers()
        .map_err(|e| format!("Failed to read CSV headers: {e}"))?
        .iter()
        .map(|h| h.trim().to_string())
        .collect();

    if headers.is_empty() {
        return Err("CSV header row is empty.".into());
    }

    let mut rows = Vec::new();
    for rec in reader.records() {
        let record = rec.map_err(|e| format!("Failed to parse CSV row: {e}"))?;
        if record.iter().all(|field| field.trim().is_empty()) {
            continue;
        }
        rows.push(record.iter().map(|s| s.trim().to_string()).collect());
    }

    if rows.is_empty() {
        return Err("CSV contains a header row but no transaction rows.".into());
    }

    Ok(RawCsvTable {
        headers,
        rows,
        delimiter,
    })
}

/// Evaluates raw CSV rows under `mapping`, validating fields and detecting existing duplicates.
pub fn evaluate_csv_rows(
    table: &RawCsvTable,
    mapping: &ColumnMapping,
    existing_assets: &[Asset],
    existing_txs: &[Transaction],
) -> Vec<ParsedCsvRow> {
    let existing_asset_ids: HashSet<String> = existing_assets
        .iter()
        .map(|a| a.id.to_ascii_uppercase())
        .collect();

    let mut parsed = Vec::with_capacity(table.rows.len());

    for (idx, row) in table.rows.iter().enumerate() {
        let row_number = idx + 1;
        let get = |col: Option<usize>| -> &str {
            col.and_then(|c| row.get(c))
                .map(String::as_str)
                .unwrap_or("")
                .trim()
        };

        let raw_date = get(mapping.date_col);
        let raw_asset = get(mapping.asset_col);
        let raw_kind = get(mapping.kind_col);
        let raw_qty = get(mapping.quantity_col);
        let raw_price = get(mapping.unit_price_col);
        let raw_fee = get(mapping.fee_col);
        let notes = get(mapping.notes_col).to_string();

        let mut errors = Vec::new();

        let date = if mapping.date_col.is_none() {
            errors.push("Map the Date column".to_string());
            None
        } else {
            match parse_flexible_date(raw_date) {
                Some(d) => Some(d),
                None => {
                    errors.push(format!("Invalid date '{raw_date}'"));
                    None
                }
            }
        };

        let asset_id = raw_asset.to_ascii_uppercase();
        if mapping.asset_col.is_none() {
            errors.push("Map the Asset column".to_string());
        } else if asset_id.is_empty() {
            errors.push("Missing asset ISIN/symbol".to_string());
        }

        let kind = match parse_kind(raw_kind) {
            Ok(k) => k,
            Err(e) => {
                errors.push(e);
                TransactionKind::Buy
            }
        };

        let quantity = if mapping.quantity_col.is_none() {
            errors.push("Map the Quantity column".to_string());
            None
        } else {
            match parse_flexible_decimal(raw_qty) {
                Some(q) if q > 0.0 => Some(q),
                _ => {
                    errors.push(format!("Invalid quantity '{raw_qty}'"));
                    None
                }
            }
        };

        let unit_price_eur = if mapping.unit_price_col.is_none() {
            errors.push("Map the Unit Price column".to_string());
            None
        } else {
            match parse_flexible_decimal(raw_price) {
                Some(p) if p > 0.0 => Some(p),
                _ => {
                    errors.push(format!("Invalid unit price '{raw_price}'"));
                    None
                }
            }
        };

        let fee_eur = if raw_fee.is_empty() {
            0.0
        } else {
            match parse_flexible_decimal(raw_fee) {
                Some(f) if f >= 0.0 => f,
                _ => {
                    errors.push(format!("Invalid fee '{raw_fee}'"));
                    0.0
                }
            }
        };

        let is_new_asset = !asset_id.is_empty() && !existing_asset_ids.contains(&asset_id);

        let status = if !errors.is_empty() {
            CsvRowStatus::Error(errors.join("; "))
        } else if let (Some(d), Some(q), Some(p)) = (date, quantity, unit_price_eur)
            && is_duplicate_tx(&asset_id, d, kind, q, p, existing_txs)
        {
            CsvRowStatus::Duplicate
        } else {
            CsvRowStatus::Ready
        };

        let selected = matches!(status, CsvRowStatus::Ready);

        parsed.push(ParsedCsvRow {
            row_number,
            selected,
            status,
            asset_id,
            is_new_asset,
            kind,
            date,
            quantity,
            unit_price_eur,
            fee_eur,
            notes,
        });
    }

    parsed
}

/// Builds a sensible local fallback `Asset` when network resolution is unavailable or offline.
pub fn placeholder_asset(asset_id: &str) -> Asset {
    let normalized = asset_id.trim().to_ascii_uppercase();
    if is_valid_isin_format(&normalized) {
        Asset {
            id: normalized.clone(),
            name: normalized.clone(),
            isin: Some(normalized.clone()),
            ticker: normalized,
            exchange: "Europe".into(),
            coingecko_id: None,
            asset_type: AssetType::Etf,
            category: "European ETF".into(),
            ter_pct: None,
        }
    } else {
        let (name, cg_id) = match normalized.as_str() {
            "BTC" | "XBT" => ("Bitcoin".into(), "bitcoin".into()),
            "ETH" => ("Ethereum".into(), "ethereum".into()),
            "SOL" => ("Solana".into(), "solana".into()),
            "ADA" => ("Cardano".into(), "cardano".into()),
            "XRP" => ("XRP".into(), "ripple".into()),
            _ => (normalized.clone(), normalized.to_ascii_lowercase()),
        };
        Asset {
            id: normalized.clone(),
            name,
            isin: None,
            ticker: normalized,
            exchange: "CoinGecko".into(),
            coingecko_id: Some(cg_id),
            asset_type: AssetType::Crypto,
            category: "Crypto".into(),
            ter_pct: None,
        }
    }
}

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

pub fn parse_flexible_date(input: &str) -> Option<NaiveDate> {
    let s = input.trim();
    if s.is_empty() {
        return None;
    }
    let date_part = s.split(['T', ' ']).next().unwrap_or(s);
    for fmt in ["%Y-%m-%d", "%d/%m/%Y", "%d-%m-%Y", "%Y/%m/%d", "%d.%m.%Y"] {
        if let Ok(d) = NaiveDate::parse_from_str(date_part, fmt) {
            return Some(d);
        }
    }
    None
}

/// Parses numbers in either US (`1,234.56`) or European (`1.234,56` / `1234,56`) formats.
pub fn parse_flexible_decimal(input: &str) -> Option<f64> {
    let cleaned: String = input
        .trim()
        .replace(['€', ' ', '\u{a0}'], "");
    if cleaned.is_empty() {
        return None;
    }

    let normalized = match (cleaned.rfind(','), cleaned.rfind('.')) {
        (Some(comma_pos), Some(dot_pos)) => {
            if comma_pos > dot_pos {
                // European: "1.234,56" -> "1234.56"
                cleaned.replace('.', "").replace(',', ".")
            } else {
                // US: "1,234.56" -> "1234.56"
                cleaned.replace(',', "")
            }
        }
        (Some(_), None) => {
            // Single decimal comma: "104,25" -> "104.25"
            cleaned.replace(',', ".")
        }
        _ => cleaned,
    };

    normalized.parse::<f64>().ok().filter(|n| n.is_finite())
}

fn detect_delimiter(header_line: &str) -> u8 {
    let semicolons = header_line.matches(';').count();
    let commas = header_line.matches(',').count();
    if semicolons > commas { b';' } else { b',' }
}

fn normalize_header(raw: &str) -> String {
    raw.trim()
        .to_ascii_lowercase()
        .replace([' ', '-', '/'], "_")
        .replace(['(', ')', '€'], "")
}

fn parse_kind(raw: &str) -> Result<TransactionKind, String> {
    match raw.trim().to_ascii_uppercase().as_str() {
        "" | "BUY" | "B" | "COMPRA" | "PURCHASE" => Ok(TransactionKind::Buy),
        "SELL" | "S" | "VENTA" | "SALE" => Ok(TransactionKind::Sell),
        other => Err(format!("Unknown kind '{other}' (use BUY or SELL)")),
    }
}

fn is_duplicate_tx(
    asset_id: &str,
    date: NaiveDate,
    kind: TransactionKind,
    quantity: f64,
    unit_price_eur: f64,
    existing_txs: &[Transaction],
) -> bool {
    existing_txs.iter().any(|tx| {
        tx.asset_id.eq_ignore_ascii_case(asset_id)
            && tx.date == date
            && tx.kind == kind
            && (tx.quantity - quantity).abs() < 1e-6
            && (tx.unit_price_eur - unit_price_eur).abs() < 1e-3
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
