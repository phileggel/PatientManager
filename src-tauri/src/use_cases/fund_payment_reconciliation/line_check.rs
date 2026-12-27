//! Whether the procedures of a line settle it: a distribution as it is typed (FPA-304), and
//! every line of a validation (FPA-301, FPA-302), judged on what is recorded then (FPA-303).

use std::collections::HashMap;

use super::data::FundCache;
use super::dto::{AmountChoice, CandidateLine, DistributionShare, FundPaymentGroupCandidate};
use super::error::{FundPaymentReconciliationError, FundPaymentReconciliationTask};
use super::orchestrator::FundPaymentReconciliationOrchestrator;
use super::validation_plan::ValidationPlan;
use crate::context::procedure::{Procedure, ProcedureError};
use crate::shared::logger::BACKEND;

/// Whether amounts add up to a line's; one that overflows does not.
fn add_up_to(line_amount: i64, amounts: impl Iterator<Item = i64>) -> bool {
    let mut amounts = amounts.peekable();
    amounts.peek().is_some()
        && amounts.try_fold(0i64, |sum, amount| sum.checked_add(amount)) == Some(line_amount)
}

impl DistributionShare {
    /// FPA-304 — an amount below the billed one is corrected or disputed, a disputed one
    /// being the procedure's to accept (FPA-212).
    fn is_settled(&self, procedure: &Procedure) -> bool {
        match self.choice {
            Some(AmountChoice::Disputed) => procedure.accepts_dispute(self.amount),
            Some(AmountChoice::Corrected) => true,
            None => procedure.is_paid_in_full_by(self.amount),
        }
    }
}

impl FundPaymentReconciliationOrchestrator {
    /// FPA-304 — whether a line can be distributed so over its procedures. Nothing is written.
    pub async fn is_distribution_accepted(
        &self,
        line_amount: i64,
        shares: Vec<DistributionShare>,
    ) -> Result<bool, FundPaymentReconciliationError> {
        let ids = shares.iter().map(|s| s.procedure_id.clone()).collect();
        let recorded: HashMap<String, Procedure> = self
            .procedure_service
            .read_procedures_by_ids(ids)
            .await?
            .into_iter()
            .map(|procedure| (procedure.id.clone(), procedure))
            .collect();
        let mut are_settled = true;
        for share in &shares {
            let procedure = recorded.get(&share.procedure_id).ok_or_else(|| {
                ProcedureError::ProcedureNotFound {
                    procedure_id: share.procedure_id.clone(),
                }
            })?;
            are_settled &= share.is_settled(procedure);
        }
        Ok(are_settled && add_up_to(line_amount, shares.iter().map(|share| share.amount)))
    }
}

impl ValidationPlan {
    /// Refuse a validation, before its first write, that leaves a line with other amounts than
    /// its procedures' (FPA-301), or a matched procedure with another fund or date (FPA-302).
    /// The groups are planned: what each procedure is paid is known.
    pub(super) fn ensure_lines_settled(
        &self,
        candidates: &[FundPaymentGroupCandidate],
    ) -> Result<(), FundPaymentReconciliationTask> {
        let planned: HashMap<&str, &Procedure> = (self.new_procedures.iter())
            .chain(self.procedures_to_update.values())
            .map(|procedure| (procedure.id.as_str(), procedure))
            .collect();
        let funds = FundCache::of([&self.recorded_funds[..], &self.new_funds].concat());
        for candidate in candidates {
            for line in &candidate.lines {
                let procedures =
                    (line.procedure_ids.iter()).filter_map(|id| planned.get(id.as_str()).copied());
                if !add_up_to(line.amount, procedures.clone().map(Procedure::amount_paid)) {
                    tracing::warn!(target: BACKEND, line_index = line.line_index, "Validation refused: a line and its procedures have different amounts");
                    return Err(FundPaymentReconciliationTask::LineAmountsDiffer {
                        line_index: line.line_index,
                    });
                }
                let differs = procedures
                    .filter(|procedure| self.matched_procedures.contains(&procedure.id))
                    .find(|procedure| {
                        !line.holds_date_of(procedure)
                            || funds.is_other_fund(&candidate.fund_label, procedure)
                    });
                if let Some(procedure) = differs {
                    tracing::warn!(target: BACKEND, procedure_id = %procedure.id, "Validation refused: a procedure has another fund or date than its line");
                    return Err(FundPaymentReconciliationTask::MatchedProcedureDiffers {
                        procedure_id: procedure.id.clone(),
                    });
                }
            }
        }
        Ok(())
    }
}

impl CandidateLine {
    fn holds_date_of(&self, procedure: &Procedure) -> bool {
        (self.procedure_start_date..=self.procedure_end_date).contains(&procedure.procedure_date)
    }
}
