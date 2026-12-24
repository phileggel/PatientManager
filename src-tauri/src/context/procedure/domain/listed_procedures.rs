//! PRO-170, PRO-310 — the procedures as the list shows them: by date, each with whether
//! it is overdue.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use specta::Type;

use super::{Procedure, ProcedureStatus};

/// PRO-310 — a procedure of the list, with whether it is overdue. Derived, never stored.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct ListedProcedure {
    pub procedure: Procedure,
    pub is_overdue: bool,
}

/// PRO-170, PRO-310 — every procedure, by procedure date ascending; two of the same date
/// keep the order they came in, the one they were recorded in. Given a part of the procedures, the marks would be wrong.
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
            procedure,
        })
        .collect()
}

fn is_overdue(procedure: &Procedure, mark: NaiveDate) -> bool {
    procedure.payment_status == ProcedureStatus::Created
        && !procedure.is_written_off()
        && procedure.procedure_date < mark
}

#[cfg(test)]
#[path = "listed_procedures_tests.rs"]
mod tests;
