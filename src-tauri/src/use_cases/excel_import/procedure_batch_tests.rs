use std::sync::Arc;

use chrono::NaiveDate;

use super::*;
use crate::context::patient::MockPatientRepository;
use crate::shared::event_bus::EventBus;

/// The patients' service, its one read answering `patient`.
fn patients_holding(patient: Patient) -> PatientService {
    let mut mock = MockPatientRepository::new();
    mock.expect_read_patients_by_ids()
        .returning(move |_| Ok(vec![patient.clone()]));
    PatientService::new(Arc::new(mock), Arc::new(EventBus::new()))
}

fn on_15_june() -> NaiveDate {
    NaiveDate::from_ymd_opt(2024, 6, 15).unwrap()
}

/// A row accepted for `patient-id-1` on 15 June 2024, nothing paid.
fn candidate(fund_id: Option<&str>, procedure_type_id: &str) -> ProcedureCandidate {
    ProcedureCandidate {
        patient_id: "patient-id-1".to_string(),
        fund_id: fund_id.map(str::to_string),
        procedure_type_id: procedure_type_id.to_string(),
        procedure_date: on_15_june(),
        billed_amount: 100_000,
        payment_method: None,
        confirmed_payment_date: None,
        paid_amount: None,
        awaited_amount: None,
    }
}

#[tokio::test]
async fn a_newer_procedure_moves_the_patients_tracking_fields() {
    let patient = Patient::restore(
        "patient-id-1".to_string(),
        false,
        Some("Marie Dupont".to_string()),
        None,
        None,
        None,
        None,
        None,
    );

    let patients = patients_holding(patient);

    let procedures = prepare_batch(vec![candidate(Some("fund-id-1"), "type-id-1")]);
    let updates = patient_tracking_updates(&patients, &procedures, &[])
        .await
        .expect("the tracking is computed");

    assert_eq!(
        updates.len(),
        1,
        "Patient should have been updated with latest_xx fields"
    );
    let updated_patient = updates[0].clone();

    assert_eq!(updated_patient.latest_date, Some(on_15_june()));
    assert_eq!(
        updated_patient.latest_procedure_type,
        Some("type-id-1".to_string())
    );
    assert_eq!(updated_patient.latest_fund, Some("fund-id-1".to_string()));
    assert_eq!(updated_patient.latest_procedure_amount, Some(100000));
}

#[tokio::test]
async fn test_patient_tracking_does_not_update_if_older_procedure() {
    // Patient already has a more recent procedure
    let existing_date = NaiveDate::from_ymd_opt(2024, 12, 1).unwrap();
    let patient = Patient::restore(
        "patient-id-1".to_string(),
        false,
        Some("Marie Dupont".to_string()),
        None,
        Some("old-type-id".to_string()),
        Some("old-fund-id".to_string()),
        Some(existing_date),
        Some(200000),
    );

    let patients = patients_holding(patient);

    let procedures = prepare_batch(vec![candidate(Some("fund-id-1"), "type-id-1")]);
    let updates = patient_tracking_updates(&patients, &procedures, &[])
        .await
        .expect("the tracking is computed");

    // Patient should NOT have been updated (existing date is newer)
    assert!(
        updates.is_empty(),
        "Patient should NOT be updated when batch procedure is older"
    );
}

#[tokio::test]
async fn test_patient_tracking_clears_latest_fund_when_newest_has_no_fund() {
    let patient = Patient::restore(
        "patient-id-1".to_string(),
        false,
        Some("Marie Dupont".to_string()),
        None,
        Some("old-type-id".to_string()),
        Some("old-fund-id".to_string()),
        Some(NaiveDate::from_ymd_opt(2024, 1, 1).unwrap()),
        Some(50000),
    );

    let patients = patients_holding(patient);

    let procedures = prepare_batch(vec![candidate(None, "new-type-id")]);
    let updates = patient_tracking_updates(&patients, &procedures, &[])
        .await
        .expect("the tracking is computed");

    let updated = updates[0].clone();
    assert_eq!(updated.latest_date, Some(on_15_june()));
    assert_eq!(
        updated.latest_procedure_type,
        Some("new-type-id".to_string())
    );
    assert_eq!(
        updated.latest_fund, None,
        "latest_fund must be cleared when newest procedure has no fund"
    );
    assert_eq!(updated.latest_procedure_amount, Some(100000));
}

#[tokio::test]
async fn patient_tracking_read_patient_db_error_returns_database_error() {
    let mut mock = MockPatientRepository::new();
    mock.expect_read_patients_by_ids()
        .returning(|_| Err(anyhow::anyhow!("no database")));
    let patients = PatientService::new(Arc::new(mock), Arc::new(EventBus::new()));

    let procedures = prepare_batch(vec![candidate(None, "type-1")]);
    let result = patient_tracking_updates(&patients, &procedures, &[]).await;

    assert!(matches!(result, Err(PatientError::DatabaseError)));
}
