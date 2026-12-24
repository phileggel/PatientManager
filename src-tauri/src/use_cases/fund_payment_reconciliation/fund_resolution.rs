//! Finding or creating the fund a statement's label names (FPA-055 to FPA-057, FPA-260).

use super::error::{FundPaymentReconciliationError, FundPaymentReconciliationTask};
use super::fund_label::{fund_identifier_of, loggable_fund_identifier};
use super::orchestrator::FundPaymentReconciliationOrchestrator;
use super::validation_plan::ValidationPlan;
use crate::context::fund::{
    is_same_identifier, same_funds, Fund, FundError, FundPaymentGroupCandidate,
};
use crate::shared::logger::BACKEND;

impl ValidationPlan {
    /// The fund a label names (e.g. "CPAM n° 931"): the recorded one that takes what is
    /// new (FPA-057), the one this validation already plans to create, or a new one
    /// added to the plan, spelled as in the statement's first group that names it,
    /// whatever the order of the corrections (FPA-260).
    pub(super) fn fund_id_of(&mut self, fund_label: &str) -> Result<String, FundError> {
        let identifier = fund_identifier_of(fund_label);
        let known = same_funds(&self.recorded_funds, &identifier)
            .first()
            .or(same_funds(&self.new_funds, &identifier).first())
            .map(|fund| fund.id.clone());
        if let Some(fund_id) = known {
            return Ok(fund_id);
        }

        let first_label = (self.statement_labels.iter())
            .find(|label| is_same_identifier(&fund_identifier_of(label), &identifier))
            .map_or(fund_label, String::as_str);
        tracing::info!(
            target: BACKEND,
            fund_identifier = loggable_fund_identifier(first_label),
            "Fund not found by identifier, creating new fund"
        );
        let fund = Fund::new(fund_identifier_of(first_label), first_label.to_string())?;
        let fund_id = fund.id.clone();
        self.new_funds.push(fund);
        Ok(fund_id)
    }
}

impl FundPaymentReconciliationOrchestrator {
    /// FPA-052 — refuse a validation holding a payment already imported, before the
    /// first write: the groups already imported were set aside before the matching.
    /// Any fund the label names may hold it (FPA-056).
    pub(super) async fn ensure_none_already_imported(
        &self,
        recorded_funds: &[Fund],
        candidates: &[FundPaymentGroupCandidate],
    ) -> Result<(), FundPaymentReconciliationError> {
        for candidate in candidates {
            let payment_date = candidate.payment_date.to_string();
            let identifier = fund_identifier_of(&candidate.fund_label);
            for fund in same_funds(recorded_funds, &identifier) {
                if self
                    .fund_payment_service
                    .exists_group(&fund.id, &payment_date, candidate.total_amount)
                    .await?
                {
                    tracing::warn!(target: BACKEND, "Validation refused: a payment is already imported");
                    return Err(FundPaymentReconciliationTask::PaymentAlreadyImported.into());
                }
            }
        }
        Ok(())
    }
}
