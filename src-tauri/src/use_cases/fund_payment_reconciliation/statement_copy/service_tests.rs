use std::path::PathBuf;

use super::*;
use crate::context::fund::MockFundRepository;
use crate::context::patient::MockPatientRepository;

/// One payment line, one line not recognised.
fn statement() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/fund_pdf/unparsed_line_present.pdf")
}

fn service() -> StatementCopyService {
    let mut patients = MockPatientRepository::new();
    patients.expect_read_all_patients().returning(|| Ok(vec![]));
    let mut funds = MockFundRepository::new();
    funds.expect_read_all_funds().returning(|| Ok(vec![]));
    StatementCopyService::new(Arc::new(patients), Arc::new(funds))
}

#[tokio::test]
async fn asc_030_no_copy_is_shown_when_the_database_cannot_be_read() {
    let mut patients = MockPatientRepository::new();
    patients
        .expect_read_all_patients()
        .returning(|| Err(anyhow::anyhow!("locked")));
    let no_patients =
        StatementCopyService::new(Arc::new(patients), Arc::new(MockFundRepository::new()));
    let refused = no_patients.prepare(&statement()).await;
    assert_eq!(refused, Err(StatementCopyError::DatabaseError));

    let mut patients = MockPatientRepository::new();
    patients.expect_read_all_patients().returning(|| Ok(vec![]));
    let mut funds = MockFundRepository::new();
    funds
        .expect_read_all_funds()
        .returning(|| Err(anyhow::anyhow!("locked")));
    let no_funds = StatementCopyService::new(Arc::new(patients), Arc::new(funds));
    let refused = no_funds.prepare(&statement()).await;
    assert_eq!(refused, Err(StatementCopyError::DatabaseError));
}

#[tokio::test]
async fn asc_014_a_copy_is_kept_until_it_is_saved_and_no_longer() {
    let dir = tempfile::tempdir().expect("a folder");
    let service = service();
    service.prepare(&statement()).await.expect("a copy");

    let nowhere = dir.path().join("missing").join("copy.txt");
    let failed = service.save(&nowhere).await;
    assert_eq!(failed, Err(StatementCopyError::CopyFailed));

    let file = dir.path().join("copy.txt");
    let saved = service.save(&file).await;
    assert_eq!(saved, Ok(()));
    assert!(service.held().copy.is_none());
}

#[tokio::test]
async fn asc_014_a_copy_given_up_is_kept_nowhere() {
    let service = service();
    service.prepare(&statement()).await.expect("a copy");
    service.discard();
    assert!(service.held().copy.is_none());
}

#[test]
fn a_preparation_that_ends_after_another_started_is_not_the_one_saved() {
    let copy = |read_count| CopiedStatement {
        lines: Vec::new(),
        page_count: 0,
        read_count,
    };
    let service = service();
    let slow = service.start_over();
    let shown = service.start_over();
    service.hold(shown, Some(copy(2)));
    service.hold(slow, Some(copy(1)));
    assert_eq!(service.held().copy, Some(copy(2)));
}
