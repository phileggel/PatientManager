//! What an import's accepted rows become: the procedures to write, and the patients
//! whose tracking fields they move.

use std::collections::HashMap;

use crate::context::patient::{Patient, PatientError, PatientService};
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

/// The patients whose tracking fields (latest_date, latest_procedure_type, ...) the
/// procedures move, as they should be stored. `new_patients` are about to be written in
/// the same unit of work, so they are not read from the database.
pub(super) async fn patient_tracking_updates(
    patients: &PatientService,
    procedures: &[Procedure],
    new_patients: &[Patient],
) -> Result<Vec<Patient>, PatientError> {
    let mut latest_per_patient: HashMap<&str, &Procedure> = HashMap::new();
    for procedure in procedures {
        let entry = latest_per_patient
            .entry(procedure.patient_id.as_str())
            .or_insert(procedure);
        if procedure.procedure_date > entry.procedure_date {
            *entry = procedure;
        }
    }

    let known_ids: Vec<String> = (latest_per_patient.keys())
        .filter(|id| !new_patients.iter().any(|p| p.id == **id))
        .map(|id| id.to_string())
        .collect();
    let mut touched = new_patients.to_vec();
    if !known_ids.is_empty() {
        touched.extend(patients.read_patients_by_ids(&known_ids).await?);
    }

    let mut updates = Vec::new();
    for mut patient in touched {
        let Some(latest) = latest_per_patient.get(patient.id.as_str()) else {
            continue;
        };

        let should_update = patient
            .latest_date
            .as_ref()
            .map(|existing_latest| latest.procedure_date > *existing_latest)
            .unwrap_or(true);

        if should_update {
            patient.latest_date = Some(latest.procedure_date);
            patient.latest_procedure_type = Some(latest.procedure_type_id.clone());
            patient.latest_procedure_amount = Some(latest.billed_amount);
            patient.latest_fund = latest.fund_id.clone();
            updates.push(patient);
        }
    }

    Ok(updates)
}

#[cfg(test)]
#[path = "procedure_batch_tests.rs"]
mod tests;
