//! PRO-060 — the five statistics of a set of procedures.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use specta::Type;

use super::Procedure;

/// PRO-060 — the statistics of a set of procedures, amounts in thousandths of a euro.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct ProcedureStatistics {
    /// Distinct patients.
    pub patient_count: u32,
    pub procedure_count: u32,
    pub billed_total: i64,
    pub received_total: i64,
    /// PRO-342 — a written-off procedure adds 0.
    pub awaited_total: i64,
}

impl ProcedureStatistics {
    pub(crate) fn of(procedures: &[Procedure]) -> Self {
        let patients: HashSet<&str> = procedures.iter().map(|p| p.patient_id.as_str()).collect();
        Self {
            patient_count: count(patients.len()),
            procedure_count: count(procedures.len()),
            billed_total: procedures.iter().map(|p| p.billed_amount).sum(),
            received_total: procedures.iter().map(received).sum(),
            awaited_total: procedures.iter().map(awaited).sum(),
        }
    }
}

/// The paid amount; missing on a procedure paid in full, the billed one.
fn received(procedure: &Procedure) -> i64 {
    match procedure.paid_amount {
        Some(paid) => paid,
        None if procedure.payment_status.is_paid_in_full() => procedure.billed_amount,
        None => 0,
    }
}

fn awaited(procedure: &Procedure) -> i64 {
    if procedure.is_written_off() {
        return 0;
    }
    (procedure.billed_amount - received(procedure)).max(0)
}

fn count(items: usize) -> u32 {
    u32::try_from(items).unwrap_or(u32::MAX)
}

#[cfg(test)]
#[path = "procedure_statistics_tests.rs"]
mod tests;
