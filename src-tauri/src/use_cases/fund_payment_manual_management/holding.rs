//! What a manual fund payment group may hold (FPM-120, FPM-121) and what its
//! procedures and its total become (FPM-210, FPM-310, FPM-320, FPM-400).

use std::collections::HashSet;

use chrono::NaiveDate;

use crate::context::fund::FundPaymentGroup;
use crate::context::procedure::{Procedure, ProcedureStatus};

/// FPM-120 — whether the group refuses what it is given: a procedure given twice
/// or not found, or one it adds that is not `Created` or of a fund other than `fund`.
/// Without a fund to compare (FPM-121), `fund` is `None` and no fund is judged.
pub(super) fn refuses(
    given: &[String],
    adds: impl Fn(&str) -> bool,
    found: &[Procedure],
    fund: Option<&str>,
) -> bool {
    let mut seen = HashSet::new();
    if !given.iter().all(|id| seen.insert(id.as_str())) {
        return true;
    }
    given.iter().any(|id| {
        let Some(procedure) = found.iter().find(|p| &p.id == id) else {
            return true;
        };
        if !adds(id) {
            return false;
        }
        let other_fund = fund.is_some_and(|fund| procedure.fund_id.as_deref() != Some(fund));
        procedure.payment_status != ProcedureStatus::Created || other_fund
    })
}

/// FPM-210 — the total of a group once it holds the `staying` procedures. `procedures`
/// holds the group's own and those added.
pub(super) fn total_after(
    group: &FundPaymentGroup,
    procedures: &[Procedure],
    staying: &HashSet<String>,
) -> i64 {
    let (own, added): (Vec<&Procedure>, Vec<&Procedure>) =
        (procedures.iter()).partition(|p| group.lines.iter().any(|line| line.procedure_id == p.id));
    let taken_out = (own.iter())
        .filter(|p| !staying.contains(&p.id))
        .map(|p| p.amount_in_fund_payment())
        .sum();
    let added = (added.iter())
        .filter(|p| staying.contains(&p.id))
        .map(|p| p.billed_amount)
        .sum();
    group.total_after(taken_out, added)
}

/// FPM-320 — a procedure the group takes: reconciled on its payment date, paid
/// its billed amount.
pub(super) fn reconciled(mut procedure: Procedure, payment_date: NaiveDate) -> Procedure {
    procedure.payment_status = ProcedureStatus::Reconciled;
    procedure.paid_amount = Some(procedure.billed_amount);
    procedure.with_fund_reconciliation_date(Some(payment_date))
}

/// FPM-310, FPM-400 — a procedure the group lets go: `Created` again, its
/// reconciliation cleared.
pub(super) fn released(mut procedure: Procedure) -> Procedure {
    procedure.payment_status = ProcedureStatus::Created;
    procedure.paid_amount = None;
    procedure.with_fund_reconciliation_date(None)
}

#[cfg(test)]
#[path = "holding_tests.rs"]
mod tests;
