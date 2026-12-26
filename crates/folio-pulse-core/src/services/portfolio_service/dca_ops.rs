use super::{DashboardData, PortfolioService, RecordTransactionRequest, ServiceError};
use crate::domain::dca::DcaPlan;
use crate::domain::transaction::{PurchaseInputMode, TransactionKind};
use chrono::NaiveDate;

impl PortfolioService {
    pub fn save_dca_plan(&self, plan: DcaPlan) -> Result<DashboardData, ServiceError> {
        if let Some(amt) = plan.amount_eur
            && (amt <= 0.0 || !amt.is_finite())
        {
            return Err(ServiceError::Validation(
                "Default DCA EUR amount must be greater than zero.".into(),
            ));
        }
        self.dca_plans.upsert_dca_plan(&plan)?;
        self.load_dashboard()
    }

    pub fn delete_dca_plan(&self, asset_id: &str) -> Result<DashboardData, ServiceError> {
        self.dca_plans.delete_dca_plan(asset_id)?;
        self.load_dashboard()
    }

    /// 1-click DCA execution: fetches the EUR price on `scheduled_date` and records a Buy for `amount_eur`.
    pub fn log_dca_occurrence(
        &self,
        asset_id: &str,
        scheduled_date: NaiveDate,
        amount_eur: f64,
    ) -> Result<DashboardData, ServiceError> {
        let asset = self
            .assets
            .get_asset(asset_id)?
            .ok_or_else(|| ServiceError::Validation(format!("Unknown asset '{asset_id}'")))?;
        self.record_transaction(RecordTransactionRequest {
            asset,
            kind: TransactionKind::Buy,
            date: scheduled_date,
            input_mode: PurchaseInputMode::ByEurAmount,
            amount_or_quantity: amount_eur,
            manual_unit_price_eur: None,
            fee_eur: 0.0,
            notes: "Scheduled DCA".into(),
        })
    }
}
