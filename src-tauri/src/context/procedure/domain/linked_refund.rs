//! A linked refund (REF-250): the fund took the money back itself, through a
//! negative line of its statement. The line's procedure is the refund.

use chrono::{Duration, NaiveDate};

use super::procedure::Procedure;
use super::procedure_status::ProcedureStatus;

/// FPA-161 — the days looked at around a line, on each side.
const WINDOW_DAYS: i64 = 1;

/// A negative line whose source is looked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NegativeLine {
    /// None while no patient holds the line's SSN.
    pub patient_id: Option<String>,
    /// The recorded funds that are the line's (FPA-055); none while it is unknown: no
    /// source is then exact.
    pub fund_ids: Vec<String>,
    pub first_day: NaiveDate,
    pub last_day: NaiveDate,
    /// As the statement gives it: negative.
    pub amount: i64,
}

impl NegativeLine {
    /// FPA-161 — the first and the last day a nearby source may be dated.
    pub fn window(&self) -> (NaiveDate, NaiveDate) {
        (
            self.first_day - Duration::days(WINDOW_DAYS),
            self.last_day + Duration::days(WINDOW_DAYS),
        )
    }

    /// The days between the line and a date, 0 within the line.
    fn days_to(&self, date: NaiveDate) -> i64 {
        (self.first_day - date)
            .max(date - self.last_day)
            .num_days()
            .max(0)
    }
}

/// A procedure a fund paid, with its patient as the user knows them.
#[derive(Debug, Clone, PartialEq)]
pub struct PaidProcedure {
    pub procedure: Procedure,
    pub patient_name: Option<String>,
    pub patient_ssn: Option<String>,
}

impl PaidProcedure {
    /// REF-252 — what it received beyond a line's amount (negative); negative
    /// when less.
    pub fn gap_with(&self, line_amount: i64) -> i64 {
        self.procedure.received_amount() + line_amount
    }

    /// FPA-244 — its patient holds an SSN, and it is not this one.
    pub fn has_other_ssn(&self, ssn: &str) -> bool {
        self.patient_ssn
            .as_deref()
            .is_some_and(|held| !held.trim().is_empty() && held != ssn)
    }
}

/// The procedures a negative line may take back.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RefundSources {
    /// REF-251 — same patient, fund and amount, the most recent first.
    pub exact: Vec<PaidProcedure>,
    /// REF-252 — the others, the patient's own first, then the closest date.
    pub nearby: Vec<PaidProcedure>,
}

impl RefundSources {
    /// REF-251, REF-252 — the sources of a line among the procedures read for it.
    pub fn of(line: &NegativeLine, paid: Vec<PaidProcedure>) -> Self {
        let (first, last) = line.window();
        let is_the_patients =
            |p: &PaidProcedure| line.patient_id.as_ref() == Some(&p.procedure.patient_id);
        let (mut exact, mut nearby): (Vec<_>, Vec<_>) = paid
            .into_iter()
            .filter(|p| p.procedure.is_refundable())
            .filter(|p| is_the_patients(p) || (first..=last).contains(&p.procedure.procedure_date))
            .partition(|p| {
                is_the_patients(p)
                    && (p.procedure.fund_id.as_ref()).is_some_and(|id| line.fund_ids.contains(id))
                    && p.gap_with(line.amount) == 0
            });
        exact.sort_by_key(|p| std::cmp::Reverse(p.procedure.procedure_date));
        nearby.sort_by_key(|p| {
            (
                !is_the_patients(p),
                line.days_to(p.procedure.procedure_date),
            )
        });
        Self { exact, nearby }
    }
}

/// What a linked refund makes of the line's procedure.
impl Procedure {
    /// REF-254 — it can become a linked refund: an amount taken back, not a refund
    /// yet. Its group is the caller's to check.
    pub fn is_linkable_line(&self) -> bool {
        self.billed_amount < 0 && self.payment_status != ProcedureStatus::OverpaymentRefund
    }

    /// The line as its source is looked for, once its statement is validated:
    /// `fund_ids` are the recorded funds that are its own.
    pub fn as_negative_line(&self, fund_ids: Vec<String>) -> NegativeLine {
        NegativeLine {
            patient_id: Some(self.patient_id.clone()),
            fund_ids,
            first_day: self.procedure_date,
            last_day: self.procedure_date,
            amount: self.billed_amount,
        }
    }

    /// REF-253 — the line's procedure once linked: the refund of the source, whose
    /// type it takes. Its amount, date and patient stay.
    pub fn become_refund_of(mut self, source: &Procedure) -> Self {
        self.payment_status = ProcedureStatus::OverpaymentRefund;
        self.take_type_of(source)
    }

    /// REF-256 — the line's procedure once its link is cancelled: in its group as
    /// the others, paid when a wire settles the group.
    pub fn undo_refund(mut self, group_is_paid: bool) -> Self {
        self.payment_status = if group_is_paid {
            ProcedureStatus::FundPaid
        } else {
            ProcedureStatus::Reconciled
        };
        self
    }
}

#[cfg(test)]
#[path = "linked_refund_tests.rs"]
mod tests;
