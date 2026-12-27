use folio_pulse_core::domain::asset::Asset;
use folio_pulse_core::domain::csv_import::{
    ColumnMapping, ParsedCsvRow, RawCsvTable, evaluate_csv_rows, parse_raw_csv,
};
use folio_pulse_core::domain::transaction::Transaction;
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub struct CsvImportModalState {
    pub open: bool,
    pub filename: String,
    pub raw_table: Option<RawCsvTable>,
    pub mapping: ColumnMapping,
    pub show_mapping: bool,
    pub rows: Vec<ParsedCsvRow>,
    pub resolved_assets: HashMap<String, Asset>,
    pub resolving_assets: bool,
    pub importing: bool,
    pub error_message: Option<String>,
}

impl CsvImportModalState {
    /// Parses a loaded CSV file and returns the list of unknown asset IDs needing resolution.
    pub fn load_csv(
        &mut self,
        filename: String,
        content: &str,
        existing_assets: &[Asset],
        existing_txs: &[Transaction],
    ) -> Result<Vec<String>, String> {
        let table = parse_raw_csv(content)?;
        let mapping = ColumnMapping::auto_detect(&table.headers);
        let show_mapping = !mapping.has_required_columns();
        let rows = evaluate_csv_rows(&table, &mapping, existing_assets, existing_txs);

        let unknown_ids = collect_unknown_ids(&rows, &HashMap::new());

        self.open = true;
        self.filename = filename;
        self.raw_table = Some(table);
        self.mapping = mapping;
        self.show_mapping = show_mapping;
        self.rows = rows;
        self.resolved_assets.clear();
        self.resolving_assets = !unknown_ids.is_empty();
        self.importing = false;
        self.error_message = None;

        Ok(unknown_ids)
    }

    pub fn reevaluate(
        &mut self,
        existing_assets: &[Asset],
        existing_txs: &[Transaction],
    ) -> Vec<String> {
        let Some(table) = &self.raw_table else {
            return Vec::new();
        };
        self.rows = evaluate_csv_rows(table, &self.mapping, existing_assets, existing_txs);
        let unknown_ids = collect_unknown_ids(&self.rows, &self.resolved_assets);
        if !unknown_ids.is_empty() {
            self.resolving_assets = true;
        }
        unknown_ids
    }

    pub fn apply_resolved_assets(&mut self, map: HashMap<String, Asset>) {
        self.resolving_assets = false;
        for (k, v) in map {
            self.resolved_assets.insert(k, v);
        }
    }

    pub fn close(&mut self) {
        self.open = false;
        self.importing = false;
        self.resolving_assets = false;
    }
}

fn collect_unknown_ids(
    rows: &[ParsedCsvRow],
    already_resolved: &HashMap<String, Asset>,
) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for r in rows {
        if !r.status.is_error()
            && r.is_new_asset
            && !r.asset_id.is_empty()
            && !already_resolved.contains_key(&r.asset_id)
            && seen.insert(r.asset_id.clone())
        {
            out.push(r.asset_id.clone());
        }
    }
    out
}
