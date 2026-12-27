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
    let updates = patient_tracking_updates(&patients, &[], &[], &procedures, &[])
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

/// `patient-id-1`, whose latest procedure is of 1 December 2024: `old-type-id`, 200,00 €.
fn patient_of_december() -> Patient {
    Patient::restore(
        "patient-id-1".to_string(),
        false,
        Some("Marie Dupont".to_string()),
        None,
        Some("old-type-id".to_string()),
        Some("old-fund-id".to_string()),
        NaiveDate::from_ymd_opt(2024, 12, 1),
        Some(200_000),
    )
}

/// The recorded procedure that `patient_of_december` keeps.
fn recorded_in_december() -> Vec<Procedure> {
    prepare_batch(vec![ProcedureCandidate {
        procedure_date: NaiveDate::from_ymd_opt(2024, 12, 1).unwrap(),
        billed_amount: 200_000,
        ..candidate(Some("old-fund-id"), "old-type-id")
    }])
}

#[tokio::test]
async fn exi_190_an_older_row_leaves_the_patient_as_they_are() {
    let patients = patients_holding(patient_of_december());

    let created = prepare_batch(vec![candidate(Some("fund-id-1"), "type-id-1")]);
    let updates = patient_tracking_updates(&patients, &recorded_in_december(), &[], &created, &[])
        .await
        .expect("the tracking is computed");

    assert!(updates.is_empty());
}

#[tokio::test]
async fn exi_190_a_cleared_month_leaves_none_of_its_procedures() {
    let patients = patients_holding(patient_of_december());

    let months = ["2024-12".to_string()];
    let updates = patient_tracking_updates(&patients, &recorded_in_december(), &months, &[], &[])
        .await
        .expect("the tracking is computed");

    assert_eq!(updates.len(), 1);
    assert_eq!(updates[0].latest_date, None);
    assert_eq!(updates[0].latest_procedure_amount, None);
}

#[tokio::test]
async fn exi_190_of_two_rows_on_one_date_the_first_of_the_workbook_counts() {
    let patients = patients_holding(patient_of_december());

    let created = prepare_batch(
        [30_000, 40_000]
            .map(|billed_amount| ProcedureCandidate {
                billed_amount,
                ..candidate(Some("fund-id-1"), "type-id-1")
            })
            .to_vec(),
    );
    let months = ["2024-12".to_string()];
    let updates =
        patient_tracking_updates(&patients, &recorded_in_december(), &months, &created, &[])
            .await
            .expect("the tracking is computed");

    assert_eq!(updates[0].latest_procedure_amount, Some(30_000));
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
    let updates = patient_tracking_updates(&patients, &[], &[], &procedures, &[])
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
    let result = patient_tracking_updates(&patients, &[], &[], &procedures, &[]).await;

    assert!(matches!(result, Err(PatientError::DatabaseError)));
}
