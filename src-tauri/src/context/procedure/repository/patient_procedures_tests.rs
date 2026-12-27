use super::super::test_support::{d, setup};
use crate::context::procedure::domain::{PaymentMethod, ProcedureRepository, ProcedureStatus};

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
