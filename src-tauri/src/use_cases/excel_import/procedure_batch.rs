//! What an import's accepted rows become: the procedures to write, and the patients
//! whose tracking fields they move.

use std::collections::HashMap;

use crate::context::patient::{LatestProcedure, Patient, PatientError, PatientService};
use crate::context::procedure::{PaymentMethod, Procedure, ProcedureCandidate, ProcedureStatus};
use crate::shared::logger::BACKEND;

/// The procedures the candidates become, each with its status and payment method. An
/// invalid candidate is left out. Nothing is written: the unit of work does.
pub(super) fn prepare_batch(candidates: Vec<ProcedureCandidate>) -> Vec<Procedure> {
    let mut procedures = Vec::with_capacity(candidates.len());

    for candidate in candidates {
        let payment_method = PaymentMethod::from_payment(
            candidate.payment_method.as_deref(),
            candidate.confirmed_payment_date,
        );
        let status = ProcedureStatus::from_payment(
            candidate.billed_amount,
            candidate.paid_amount,
            candidate.confirmed_payment_date,
            candidate.payment_method.as_deref(),
            candidate.fund_id.as_deref(),
        );

        match Procedure::new(
            candidate.patient_id,
            candidate.fund_id,
            candidate.procedure_type_id,
            candidate.procedure_date,
            candidate.billed_amount,
            payment_method,
            None,
            candidate.confirmed_payment_date,
            candidate.paid_amount,
            status,
        ) {
            Ok(procedure) => procedures.push(procedure),
            Err(e) => {
                tracing::warn!(target: BACKEND, error = %e, "Skipping invalid procedure candidate in batch");
            }
        }
    }

    procedures
}

/// EXI-190 — the patients who had a procedure in a month to clear or have one created, each
/// with the tracking fields of the most recent of the procedures they are left with; those
/// it changes only. `recorded` is every stored procedure, in the order recorded.
/// `new_patients` are about to be written in the same unit of work, so they are not read
/// from the database.
pub(super) async fn patient_tracking_updates(
    patients: &PatientService,
    recorded: &[Procedure],
    months_to_clear: &[String],
    created: &[Procedure],
    new_patients: &[Patient],
) -> Result<Vec<Patient>, PatientError> {
    let (cleared, kept): (Vec<&Procedure>, Vec<&Procedure>) =
        (recorded.iter()).partition(|procedure| months_to_clear.contains(&month_of(procedure)));
    let mut left: HashMap<&str, Vec<&Procedure>> = (cleared.into_iter().chain(created))
        .map(|procedure| (procedure.patient_id.as_str(), Vec::new()))
        .collect();
    for procedure in kept.into_iter().chain(created) {
        if let Some(theirs) = left.get_mut(procedure.patient_id.as_str()) {
            theirs.push(procedure);
        }
    }

    let known_ids: Vec<String> = (left.keys())
        .filter(|id| !new_patients.iter().any(|p| p.id == **id))
        .map(|id| id.to_string())
        .collect();
    let mut touched = new_patients.to_vec();
    if !known_ids.is_empty() {
        touched.extend(patients.read_patients_by_ids(&known_ids).await?);
    }

    let mut updates = Vec::new();
    for mut patient in touched {
        let Some(theirs) = left.get(patient.id.as_str()) else {
            continue;
        };
        if patient.recompute_latest_procedure(theirs.iter().map(|p| as_latest(p))) {
            updates.push(patient);
        }
    }

    Ok(updates)
}

/// The month of a procedure, as `months_to_clear` writes it (YYYY-MM).
fn month_of(procedure: &Procedure) -> String {
    procedure.procedure_date.format("%Y-%m").to_string()
}

/// What the patient's defaults keep of this procedure.
fn as_latest(procedure: &Procedure) -> LatestProcedure {
    LatestProcedure::new(
        procedure.procedure_date,
        procedure.procedure_type_id.clone(),
        procedure.fund_id.clone(),
        procedure.billed_amount,
    )
}

#[cfg(test)]
#[path = "procedure_batch_tests.rs"]
mod tests;
