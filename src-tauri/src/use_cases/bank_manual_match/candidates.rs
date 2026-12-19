//! What the manual matching offers, in its order (BSM-070, BSM-071), and the
//! total of a selection (BSM-072, BSM-073).

use std::cmp::Ordering;
use std::collections::HashSet;

use chrono::NaiveDate;

use crate::context::fund::FundPaymentGroup;
use crate::context::procedure::{Procedure, ProcedureError};
use crate::BACKEND;

use super::error::BankManualMatchError;
use super::orchestrator::{
    distinct, parse_date, BankManualMatchOrchestrator, DirectPaymentProcedureCandidate,
    FundGroupCandidate,
};

/// The days before an entry's date that its first list covers (R6, R14).
pub(super) const WINDOW_DAYS: i64 = 7;

/// The bounds of "every date" (R12, R20). The `expect`s are compile-time
/// invariants: year 1 and year 9999 are valid Gregorian dates.
#[allow(clippy::expect_used)]
fn all_dates() -> (NaiveDate, NaiveDate) {
    (
        NaiveDate::from_ymd_opt(1, 1, 1).expect("sentinel date is valid"),
        NaiveDate::from_ymd_opt(9999, 12, 31).expect("sentinel date is valid"),
    )
}

/// BSM-070, BSM-071 — the newest date first, then the ascending identifier.
fn newest_first(a: (&NaiveDate, &str), b: (&NaiveDate, &str)) -> Ordering {
    b.0.cmp(a.0).then_with(|| a.1.cmp(b.1))
}

impl BankManualMatchOrchestrator {
    /// R6 — the unsettled groups dated from `WINDOW_DAYS` before the wire's
    /// date to that date, in BSM-070's order.
    pub async fn get_unsettled_fund_groups(
        &self,
        transfer_date: &str,
    ) -> Result<Vec<FundGroupCandidate>, BankManualMatchError> {
        let date = parse_date(transfer_date)?;
        let date_min = date - chrono::Duration::days(WINDOW_DAYS);
        self.unsettled_groups(|g| g.payment_date >= date_min && g.payment_date <= date)
            .await
    }

    /// R12 — every unsettled group, whatever its date, in BSM-070's order.
    pub async fn get_all_unsettled_fund_groups(
        &self,
    ) -> Result<Vec<FundGroupCandidate>, BankManualMatchError> {
        self.unsettled_groups(|_| true).await
    }

    async fn unsettled_groups(
        &self,
        dated: impl Fn(&FundPaymentGroup) -> bool,
    ) -> Result<Vec<FundGroupCandidate>, BankManualMatchError> {
        let mut groups: Vec<FundPaymentGroup> = self
            .fund_payment_service
            .read_all_groups()
            .await?
            .into_iter()
            .filter(|g| !g.is_locked && dated(g))
            .collect();
        groups.sort_by(|a, b| newest_first((&a.payment_date, &a.id), (&b.payment_date, &b.id)));
        Ok(groups.into_iter().map(group_to_candidate).collect())
    }

    /// R14 — the `Created` procedures dated from `WINDOW_DAYS` before the
    /// payment's date to that date, in BSM-071's order.
    pub async fn get_eligible_procedures_for_direct_payment(
        &self,
        payment_date: &str,
    ) -> Result<Vec<DirectPaymentProcedureCandidate>, BankManualMatchError> {
        let date = parse_date(payment_date)?;
        let date_min = date - chrono::Duration::days(WINDOW_DAYS);
        self.created_procedures(date_min, date).await
    }

    /// R20 — every `Created` procedure, whatever its date, in BSM-071's order.
    pub async fn get_all_eligible_procedures_for_direct_payment(
        &self,
    ) -> Result<Vec<DirectPaymentProcedureCandidate>, BankManualMatchError> {
        let (first, last) = all_dates();
        self.created_procedures(first, last).await
    }

    async fn created_procedures(
        &self,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<Vec<DirectPaymentProcedureCandidate>, BankManualMatchError> {
        let mut procedures = self
            .procedure_service
            .find_created_in_date_range(from, to)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "created_procedures: find_created_in_date_range failed");
                ProcedureError::DatabaseError
            })?;
        procedures
            .sort_by(|a, b| newest_first((&a.procedure_date, &a.id), (&b.procedure_date, &b.id)));
        Ok(procedures.into_iter().map(procedure_to_candidate).collect())
    }

    /// BSM-072, BSM-073 — the total amounts of the selected groups, each
    /// counted once, whatever their status; a group that does not exist adds
    /// nothing.
    pub async fn get_fund_groups_total(
        &self,
        group_ids: Vec<String>,
    ) -> Result<i64, BankManualMatchError> {
        // One read for the whole selection (BE-28).
        let selected: HashSet<String> = distinct(group_ids).into_iter().collect();
        if selected.is_empty() {
            return Ok(0);
        }
        let groups = self.fund_payment_service.read_all_groups().await?;
        Ok(groups
            .iter()
            .filter(|g| selected.contains(&g.id))
            .map(|g| g.total_amount)
            .sum())
    }

    /// BSM-072, BSM-073 — the billed amounts of the selected procedures, each
    /// counted once, whatever their status; a procedure that does not exist
    /// adds nothing.
    pub async fn get_procedures_total(
        &self,
        procedure_ids: Vec<String>,
    ) -> Result<i64, BankManualMatchError> {
        let procedures = self
            .procedure_service
            .read_procedures_by_ids(distinct(procedure_ids))
            .await?;
        Ok(procedures.iter().map(|p| p.billed_amount).sum())
    }
}

pub(super) fn group_to_candidate(g: FundPaymentGroup) -> FundGroupCandidate {
    FundGroupCandidate {
        group_id: g.id,
        fund_id: g.fund_id,
        payment_date: g.payment_date.format("%Y-%m-%d").to_string(),
        total_amount: g.total_amount,
    }
}

pub(super) fn procedure_to_candidate(p: Procedure) -> DirectPaymentProcedureCandidate {
    DirectPaymentProcedureCandidate {
        procedure_id: p.id,
        patient_id: p.patient_id,
        procedure_date: p.procedure_date.format("%Y-%m-%d").to_string(),
        billed_amount: p.billed_amount,
    }
}

#[cfg(test)]
#[path = "candidates_tests.rs"]
mod tests;
