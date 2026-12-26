use crate::domain::asset::Asset;
use crate::domain::money::format_eur;
use crate::domain::portfolio::PortfolioHistoryPoint;
use crate::domain::transaction::{Transaction, TransactionKind};
use chrono::NaiveDate;
use std::collections::{BTreeMap, HashMap};

/// Visual buy / DCA marker aligned with a point on the portfolio performance curve.
#[derive(Debug, Clone, PartialEq)]
pub struct BuyChartMarker {
    pub date: NaiveDate,
    pub portfolio_value_eur: f64,
    pub total_bought_eur: f64,
    pub summary_label: String,
}

/// Aggregates Buy transactions by date and aligns each marker with the portfolio value on that day.
pub fn build_buy_markers(
    transactions: &[Transaction],
    assets: &[Asset],
    history: &[PortfolioHistoryPoint],
) -> Vec<BuyChartMarker> {
    if transactions.is_empty() || history.is_empty() {
        return Vec::new();
    }

    let asset_map: HashMap<&str, &Asset> = assets.iter().map(|a| (a.id.as_str(), a)).collect();
    let history_map: BTreeMap<NaiveDate, f64> = history
        .iter()
        .map(|p| (p.date, p.market_value_eur))
        .collect();

    let mut grouped: BTreeMap<NaiveDate, Vec<(String, f64)>> = BTreeMap::new();
    for tx in transactions {
        if tx.kind != TransactionKind::Buy {
            continue;
        }
        let code = asset_map
            .get(tx.asset_id.as_str())
            .map(|a| a.display_code())
            .unwrap_or_else(|| tx.asset_id.clone());
        grouped
            .entry(tx.date)
            .or_default()
            .push((code, tx.net_cash_flow_eur()));
    }

    let mut markers = Vec::with_capacity(grouped.len());
    for (date, buys) in grouped {
        let Some(&portfolio_value_eur) = history_map
            .get(&date)
            .or_else(|| history_map.range(..=date).next_back().map(|(_, v)| v))
        else {
            continue;
        };

        let total_bought_eur: f64 = buys.iter().map(|(_, amt)| *amt).sum();
        let details: Vec<String> = buys
            .iter()
            .map(|(code, amt)| format!("{code} {}", format_eur(*amt)))
            .collect();
        let summary_label = format!("DCA / Buy: {}", details.join(", "));

        markers.push(BuyChartMarker {
            date,
            portfolio_value_eur,
            total_bought_eur,
            summary_label,
        });
    }

    markers
}
