use chrono::NaiveDate;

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
                    "quantity"
                        | "qty"
                        | "units"
                        | "shares"
                        | "cantidad"
                        | "participaciones"
                        | "titulos"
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
    let cleaned: String = input.trim().replace(['€', ' ', '\u{a0}'], "");
    if cleaned.is_empty() {
        return None;
    }

    let normalized = match (cleaned.rfind(','), cleaned.rfind('.')) {
        (Some(comma_pos), Some(dot_pos)) => {
            if comma_pos > dot_pos {
                cleaned.replace('.', "").replace(',', ".")
            } else {
                cleaned.replace(',', "")
            }
        }
        (Some(_), None) => cleaned.replace(',', "."),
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
