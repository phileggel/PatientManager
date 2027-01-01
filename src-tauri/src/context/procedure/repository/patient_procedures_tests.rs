use super::super::test_support::{created, d, setup};
use crate::context::procedure::domain::{
    PaymentMethod, Procedure, ProcedureRepository, ProcedureStatus,
};

#[tokio::test]
async fn read_procedures_by_patient_id_returns_matching() {
    let repo = setup().await;
    repo.create_procedure(
        "p1".into(),
        None,
        "t1".into(),
        d("2026-01-01"),
        0,
        PaymentMethod::None,
        None,
        None,
        None,
        ProcedureStatus::Created,
    )
    .await
    .unwrap();
    repo.create_procedure(
        "p2".into(),
        None,
        "t1".into(),
        d("2026-01-02"),
        0,
        PaymentMethod::None,
        None,
        None,
        None,
        ProcedureStatus::Created,
    )
    .await
    .unwrap();
    let result = repo.read_procedures_by_patient_id("p1").await.unwrap();
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].patient_id, "p1");
}

/// PRO-270 — of two on one date, the first recorded is the patient's latest.
#[tokio::test]
async fn pro_270_a_patient_s_procedures_are_read_in_the_order_they_were_recorded() {
    let repo = setup().await;
    let mut recorded = Vec::new();
    for _ in 0..6 {
        recorded.push(created(&repo, "2026-01-01").await);
    }
    let patient_id = recorded[0].patient_id.clone();

    let read = repo
        .read_procedures_by_patient_id(&patient_id)
        .await
        .unwrap();

    let ids = |procedures: Vec<Procedure>| procedures.into_iter().map(|p| p.id).collect::<Vec<_>>();
    assert_eq!(ids(read), ids(recorded));
}

/// PRO-264 — two patients' procedures come in one order, that in which they were recorded.
#[tokio::test]
async fn pro_264_several_patients_procedures_are_read_in_the_order_they_were_recorded() {
    let repo = setup().await;
    let mut recorded = Vec::new();
    for patient_id in ["p2", "p3", "p1", "p2"] {
        let procedure = (repo.create_procedure(
            patient_id.into(),
            None,
            "t1".into(),
            d("2026-01-01"),
            0,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::Created,
        ))
        .await
        .unwrap();
        recorded.push(procedure.id);
    }

    let read = repo
        .read_procedures_by_patient_ids(&["p1".to_string(), "p2".to_string()])
        .await
        .unwrap();

    let read: Vec<&str> = read.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(read, [&recorded[0], &recorded[2], &recorded[3]]);
}
