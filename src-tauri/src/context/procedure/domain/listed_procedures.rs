//! PRO-170, PRO-310 — the procedures as the list shows them: by date, each with whether
//! it is overdue, what is awaited on it and what may be done with it.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use specta::Type;

use super::{AwaitedFrom, Procedure, ProcedureStatus, ReadPayment};

/// A procedure of a list, with what the list says of it. Derived, never stored.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct ListedProcedure {
    pub procedure: Procedure,
    /// PRO-310
    pub is_overdue: bool,
    /// PRO-331
    pub awaited_amount: i64,
    /// PRO-332
    pub awaited_from: AwaitedFrom,
    /// PRO-334
    pub payment: ReadPayment,
    pub actions: ProcedureActions,
}

/// What the list and the window offer to do with a procedure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct ProcedureActions {
    /// PRO-190 — change more than its type.
    pub can_edit: bool,
    /// PRO-030A
    pub can_delete: bool,
    /// REF-010 — a source with nothing received is offered too, and refused when asked.
    pub can_refund: bool,
    /// REF-250
    pub can_link: bool,
    /// PRO-340
    pub can_write_off: bool,
    /// PRO-335
    pub can_change_expected_payment_method: bool,
}

impl Procedure {
    /// What may be done with it, by what it holds alone: a record that names it may still
    /// have the deletion refused (PRO-030B).
    pub(crate) fn actions(&self) -> ProcedureActions {
        let status = self.payment_status;
        let is_negative = self.billed_amount < 0;
        ProcedureActions {
            can_edit: !status.is_blocking(),
            can_delete: self.ensure_deletable().is_ok(),
            can_refund: status.is_paid_by_fund() && !is_negative,
            can_link: status.is_in_fund_payment() && is_negative,
            can_write_off: self.is_unpaid(),
            can_change_expected_payment_method: self.can_change_expected_payment_method(),
        }
    }
}

/// PRO-170, PRO-310 — every procedure, by procedure date ascending; two of the same date
/// keep the order they came in, the one they were recorded in. Given a part of the
/// procedures the marks would be wrong, except written-off ones alone: none is overdue.
pub(crate) fn listed(mut procedures: Vec<Procedure>) -> Vec<ListedProcedure> {
    // The reconciliation high-water mark: none, and nothing is overdue.
    let mark = procedures
        .iter()
        .filter(|p| p.payment_status.is_fund_reconciled())
        .map(|p| p.procedure_date)
        .max();
    procedures.sort_by_key(|p| p.procedure_date);
    procedures
        .into_iter()
        .map(|procedure| ListedProcedure {
            is_overdue: mark.is_some_and(|mark| is_overdue(&procedure, mark)),
            awaited_amount: procedure.awaited_amount(),
            awaited_from: procedure.awaited_from(),
            payment: procedure.read_payment(),
            actions: procedure.actions(),
            procedure,
        })
        .collect()
}

fn is_overdue(procedure: &Procedure, mark: NaiveDate) -> bool {
    procedure.payment_status == ProcedureStatus::Created
        && !procedure.is_written_off()
        && procedure.expected_payment_method().is_fund()
        && procedure.procedure_date < mark
}

#[cfg(test)]
#[path = "listed_procedures_tests.rs"]
mod tests;
