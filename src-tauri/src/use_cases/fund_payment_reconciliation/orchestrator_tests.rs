use super::*;
use crate::use_cases::fund_payment_reconciliation::{CandidateLine, SplitPart};
use std::sync::Arc;

/// The first line of a statement, over January 2026, with the procedures it takes.
fn line_of_january(amount: i64, procedure_ids: &[&str]) -> CandidateLine {
    CandidateLine {
        line_index: 0,
        procedure_start_date: NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
        procedure_end_date: NaiveDate::from_ymd_opt(2026, 1, 31).unwrap(),
        amount,
        procedure_ids: procedure_ids.iter().map(|id| id.to_string()).collect(),
    }
}

fn candidate_with_total(total_amount: i64) -> FundPaymentGroupCandidate {
    FundPaymentGroupCandidate {
        fund_label: "CPAM".to_string(),
        payment_date: NaiveDate::from_ymd_opt(2026, 8, 26).unwrap(),
        total_amount,
        matched_amount: 0,
        is_fully_covered: false,
        lines: vec![line_of_january(total_amount, &[])],
        recorded_for_others: vec![],
    }
}

#[test]
fn test_fpa_075_a_batch_of_positive_totals_passes_the_check() {
    assert!(ensure_totals_are_positive(&[]).is_ok());
    assert!(
        ensure_totals_are_positive(&[candidate_with_total(1), candidate_with_total(38_400)])
            .is_ok()
    );
}

#[test]
fn test_fpa_075_one_total_that_is_not_positive_rejects_the_batch() {
    for total in [0, -26_500] {
        let err = ensure_totals_are_positive(&[
            candidate_with_total(38_400),
            candidate_with_total(total),
        ])
        .expect_err("a total that is not positive");
        assert_eq!(
            serde_json::to_value(&err).expect("serialize"),
            serde_json::json!({ "code": "TotalAmountNotPositive" }),
            "{total}"
        );
    }
}

use crate::context::fund::{
    Fund, FundRepository, FundService, MockFundPaymentRepository, MockFundRepository,
};
use crate::context::procedure::{
    MockProcedureRepository, PaymentMethod, Procedure, ProcedureRefund, ProcedureRepository,
};
use crate::shared::event_bus::EventBus;

use crate::context::patient::Patient;
use crate::use_cases::fund_payment_reconciliation::uow::{
    StatementValidationOperation, StatementValidationUnitOfWork,
};
use std::sync::Mutex;

/// What a validation handed to its unit of work.
#[derive(Default, Clone)]
struct Written {
    funds: Vec<Fund>,
    patients: Vec<Patient>,
    patients_updated: Vec<Patient>,
    procedures: Vec<Procedure>,
    procedures_updated: Vec<Procedure>,
    groups: Vec<FundPaymentGroup>,
    refunds: Vec<ProcedureRefund>,
}

#[async_trait::async_trait]
impl StatementValidationUnitOfWork for Written {
    async fn create_funds(&mut self, funds: &[Fund]) -> anyhow::Result<()> {
        self.funds.extend_from_slice(funds);
        Ok(())
    }
    async fn create_patients(&mut self, patients: &[Patient]) -> anyhow::Result<()> {
        self.patients.extend_from_slice(patients);
        Ok(())
    }
    async fn update_patients(&mut self, patients: &[Patient]) -> anyhow::Result<()> {
        self.patients_updated.extend_from_slice(patients);
        Ok(())
    }
    async fn create_procedures(&mut self, procedures: &[Procedure]) -> anyhow::Result<()> {
        self.procedures.extend_from_slice(procedures);
        Ok(())
    }
    async fn update_procedures(&mut self, procedures: &[Procedure]) -> anyhow::Result<()> {
        self.procedures_updated.extend_from_slice(procedures);
        Ok(())
    }
    async fn create_groups(&mut self, groups: &[FundPaymentGroup]) -> anyhow::Result<()> {
        self.groups.extend_from_slice(groups);
        Ok(())
    }
    async fn create_refunds(&mut self, refunds: &[ProcedureRefund]) -> anyhow::Result<()> {
        self.refunds.extend_from_slice(refunds);
        Ok(())
    }
}

/// A transaction manager without a database: what an operation wrote is
/// kept when it commits, and dropped when the commit is made to fail.
#[derive(Default)]
struct RecordingManager {
    committed: Mutex<Option<Written>>,
    fail_on_commit: bool,
}

impl RecordingManager {
    fn committed(&self) -> Option<Written> {
        self.committed.lock().expect("lock").clone()
    }
}

#[async_trait::async_trait]
impl StatementValidationTransactionManager for RecordingManager {
    async fn run(&self, operation: StatementValidationOperation) -> anyhow::Result<()> {
        let mut written = Written::default();
        operation(&mut written).await?;
        if self.fail_on_commit {
            anyhow::bail!("the transaction did not commit");
        }
        *self.committed.lock().expect("lock") = Some(written);
        Ok(())
    }
}

/// Build an orchestrator wired with the three repository mocks and a
/// recording unit of work. Each test configures only the methods it
/// expects to hit — mockall panics on any unconfigured call, which keeps
/// the contract between orchestrator and repositories explicit: a
/// validation reads through them and writes through its unit of work only.
fn make_orchestrator_on(
    manager: Arc<RecordingManager>,
    fund_repo: MockFundRepository,
    fund_payment_repo: MockFundPaymentRepository,
    procedure_repo: MockProcedureRepository,
) -> FundPaymentReconciliationOrchestrator {
    let bus = Arc::new(EventBus::new());
    let fund_repo_arc: Arc<dyn FundRepository> = Arc::new(fund_repo);
    let fund_service = Arc::new(FundService::new(fund_repo_arc, bus.clone()));
    let fund_payment_service = Arc::new(FundPaymentService::new(
        Arc::new(fund_payment_repo),
        bus.clone(),
    ));
    let procedure_repo_arc: Arc<dyn ProcedureRepository> = Arc::new(procedure_repo);
    let procedure_service = Arc::new(ProcedureService::new(procedure_repo_arc, bus));
    FundPaymentReconciliationOrchestrator::new(
        fund_service,
        procedure_service,
        fund_payment_service,
        manager,
    )
}

fn make_orchestrator(
    fund_repo: MockFundRepository,
    fund_payment_repo: MockFundPaymentRepository,
    procedure_repo: MockProcedureRepository,
) -> FundPaymentReconciliationOrchestrator {
    make_orchestrator_on(
        Arc::new(RecordingManager::default()),
        fund_repo,
        fund_payment_repo,
        procedure_repo,
    )
}

fn created_procedure(id: &str, billed_amount: i64) -> Procedure {
    Procedure::restore(
        id.to_string(),
        "patient-1".to_string(),
        Some("fund-1".to_string()),
        "type-1".to_string(),
        NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
        billed_amount,
        PaymentMethod::None,
        None,
        None,
        None,
        ProcedureStatus::Created,
    )
}

fn candidate(
    fund_label: &str,
    total_amount: i64,
    procedure_ids: &[&str],
) -> FundPaymentGroupCandidate {
    FundPaymentGroupCandidate {
        fund_label: fund_label.to_string(),
        payment_date: NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
        total_amount,
        matched_amount: total_amount,
        is_fully_covered: true,
        lines: vec![line_of_january(total_amount, procedure_ids)],
        recorded_for_others: vec![],
    }
}

/// FPA-260 (R17) — when `fund_label` resolves to an already-existing fund
/// (no `n°` extraction needed, exact identifier match), the orchestrator
/// reuses the fund: the group is the fund's and no fund is created.
#[tokio::test]
async fn create_multiple_with_auto_corrections_resolves_existing_fund() -> anyhow::Result<()> {
    let mut fund_repo = MockFundRepository::new();
    fund_repo.expect_read_all_funds().returning(|| {
        Ok(vec![Fund::restore(
            "fund-1".to_string(),
            "CPAM93".to_string(),
            "CPAM93".to_string(),
        )])
    });
    let mut fund_payment_repo = MockFundPaymentRepository::new();
    fund_payment_repo
        .expect_find_equal_group_ids()
        .returning(|_, _, _| Ok(vec![]));
    let mut procedure_repo = MockProcedureRepository::new();
    procedure_repo
        .expect_read_procedures_by_ids()
        .returning(|_| Ok(vec![created_procedure("proc-1", 50_000)]));
    procedure_repo
        .expect_read_procedure()
        .returning(|_| Ok(None));
    let manager = Arc::new(RecordingManager::default());
    let orchestrator = make_orchestrator_on(
        manager.clone(),
        fund_repo,
        fund_payment_repo,
        procedure_repo,
    );

    let groups = orchestrator
        .create_multiple_with_auto_corrections(
            vec![candidate("CPAM93", 50_000, &["proc-1"])],
            vec![],
            patient_service_finding_nobody(),
        )
        .await?;

    assert_eq!(groups[0].total_amount, 50_000);
    assert_eq!(groups[0].fund_id, "fund-1");
    let written = manager.committed().expect("committed");
    assert!(written.funds.is_empty());
    assert_eq!(written.groups.len(), 1);
    Ok(())
}

/// Batch happy path — a validation with one
/// candidate of an unknown fund hands its unit of work the
/// fund to create, the group, and the procedure set to `Reconciled`.
#[tokio::test]
async fn create_multiple_with_auto_corrections_creates_groups() -> anyhow::Result<()> {
    let mut fund_repo = MockFundRepository::new();
    fund_repo.expect_read_all_funds().returning(|| Ok(vec![]));
    let mut procedure_repo = MockProcedureRepository::new();
    procedure_repo
        .expect_read_procedures_by_ids()
        .returning(|_| Ok(vec![created_procedure("proc-1", 75_000)]));
    // verify_group_integrity reads each line's procedure once the data is committed.
    procedure_repo
        .expect_read_procedure()
        .returning(|_| Ok(None));
    let manager = Arc::new(RecordingManager::default());
    let orchestrator = make_orchestrator_on(
        manager.clone(),
        fund_repo,
        MockFundPaymentRepository::new(),
        procedure_repo,
    );

    let groups = orchestrator
        .create_multiple_with_auto_corrections(
            vec![candidate("CPAM n° 75", 75_000, &["proc-1"])],
            vec![],
            patient_service_finding_nobody(),
        )
        .await?;

    let written = manager.committed().expect("committed");
    assert_eq!(written.funds.len(), 1);
    assert_eq!(written.funds[0].fund_identifier, "75");
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].total_amount, 75_000);
    assert_eq!(groups[0].fund_id, written.funds[0].id);
    assert_eq!(written.groups[0].id, groups[0].id);
    assert_eq!(written.procedures_updated.len(), 1);
    let reconciled = &written.procedures_updated[0];
    assert_eq!(reconciled.payment_status, ProcedureStatus::Reconciled);
    assert_eq!(reconciled.paid_amount, Some(75_000));
    assert_eq!(
        reconciled.fund_reconciliation_date,
        NaiveDate::from_ymd_opt(2026, 1, 15)
    );
    Ok(())
}

fn patient_service_finding_nobody() -> Arc<crate::context::patient::PatientService> {
    use crate::context::patient::{MockPatientRepository, PatientService};
    let mut patient_repo = MockPatientRepository::new();
    patient_repo
        .expect_find_patients_by_ssns()
        .returning(|_| Ok(vec![]));
    Arc::new(PatientService::new(
        Arc::new(patient_repo),
        Arc::new(EventBus::new()),
    ))
}

fn validation_with_corrections() -> (
    MockFundRepository,
    MockProcedureRepository,
    Vec<FundPaymentGroupCandidate>,
    Vec<AutoCorrection>,
) {
    let mut fund_repo = MockFundRepository::new();
    fund_repo.expect_read_all_funds().returning(|| Ok(vec![]));
    let mut procedure_repo = MockProcedureRepository::new();
    procedure_repo
        .expect_read_procedures_by_ids()
        .returning(|_| Ok(vec![created_procedure("proc-1", 75_000)]));
    procedure_repo
        .expect_read_procedures_by_patient_ids()
        .returning(|_| Ok(vec![]));
    procedure_repo
        .expect_read_procedure()
        .returning(|_| Ok(None));
    let corrections = vec![
        AutoCorrection::AmountMismatch {
            procedure_id: "proc-1".to_string(),
            pdf_amount: 60_000,
        },
        AutoCorrection::CreateProcedure {
            line_index: 0,
            ssn: "1234567890123".to_string(),
            patient_name: "Nom Prenom".to_string(),
            procedure_date: NaiveDate::from_ymd_opt(2026, 1, 10).unwrap(),
            billed_amount: 40_000,
            pdf_fund_label: "CPAM n° 75".to_string(),
        },
    ];
    (
        fund_repo,
        procedure_repo,
        vec![candidate("CPAM n° 75", 100_000, &["proc-1"])],
        corrections,
    )
}

/// FPA-076 — the corrections, the patient, fund and procedure they create,
/// the group and the reconciliation of its procedures reach one unit of
/// work together: the repositories (mocks without a write expectation)
/// are never written through.
#[tokio::test]
async fn test_fpa_076_a_validation_hands_every_write_to_one_unit_of_work() -> anyhow::Result<()> {
    let (fund_repo, procedure_repo, candidates, corrections) = validation_with_corrections();
    let manager = Arc::new(RecordingManager::default());
    let orchestrator = make_orchestrator_on(
        manager.clone(),
        fund_repo,
        MockFundPaymentRepository::new(),
        procedure_repo,
    );

    let groups = orchestrator
        .create_multiple_with_auto_corrections(
            candidates,
            corrections,
            patient_service_finding_nobody(),
        )
        .await?;

    let written = manager.committed().expect("committed");
    // One fund for the group and the created procedure, not two.
    assert_eq!(written.funds.len(), 1);
    assert_eq!(written.patients.len(), 1);
    assert_eq!(written.procedures.len(), 1);
    let created = &written.procedures[0];
    assert_eq!(created.patient_id, written.patients[0].id);
    assert_eq!(
        created.fund_id.as_deref(),
        Some(written.funds[0].id.as_str())
    );
    assert_eq!(created.payment_status, ProcedureStatus::Reconciled);
    assert_eq!(created.paid_amount, Some(40_000));
    assert_eq!(
        created.fund_reconciliation_date,
        NaiveDate::from_ymd_opt(2026, 1, 15)
    );
    // The corrected procedure carries its correction and its reconciliation.
    assert_eq!(written.procedures_updated.len(), 1);
    let corrected = &written.procedures_updated[0];
    assert_eq!(corrected.billed_amount, 60_000);
    assert_eq!(corrected.paid_amount, Some(60_000));
    assert_eq!(corrected.payment_status, ProcedureStatus::Reconciled);
    // The group holds both procedures.
    assert_eq!(groups.len(), 1);
    let lines: Vec<&str> = written.groups[0]
        .lines
        .iter()
        .map(|line| line.procedure_id.as_str())
        .collect();
    assert_eq!(lines, vec!["proc-1", created.id.as_str()]);
    Ok(())
}

/// FPA-259 — two procedures created for the same unknown SSN share one new
/// patient, and each is an "Import" procedure.
#[tokio::test]
async fn fpa_259_two_created_procedures_of_one_unknown_ssn_share_one_patient() -> anyhow::Result<()>
{
    let mut fund_repo = MockFundRepository::new();
    fund_repo.expect_read_all_funds().returning(|| Ok(vec![]));
    let mut procedure_repo = MockProcedureRepository::new();
    procedure_repo
        .expect_read_procedure()
        .returning(|_| Ok(None));
    let create = |billed_amount: i64| AutoCorrection::CreateProcedure {
        line_index: 0,
        ssn: "1234567890123".to_string(),
        patient_name: "Nom Prenom".to_string(),
        procedure_date: NaiveDate::from_ymd_opt(2026, 1, 10).unwrap(),
        billed_amount,
        pdf_fund_label: "CPAM n° 75".to_string(),
    };
    let manager = Arc::new(RecordingManager::default());
    let orchestrator = make_orchestrator_on(
        manager.clone(),
        fund_repo,
        MockFundPaymentRepository::new(),
        procedure_repo,
    );

    orchestrator
        .create_multiple_with_auto_corrections(
            vec![candidate("CPAM n° 75", 70_000, &[])],
            vec![create(40_000), create(30_000)],
            patient_service_finding_nobody(),
        )
        .await?;

    let written = manager.committed().expect("committed");
    assert_eq!(written.patients.len(), 1);
    assert_eq!(written.procedures.len(), 2);
    for procedure in &written.procedures {
        assert_eq!(procedure.patient_id, written.patients[0].id);
        assert_eq!(procedure.procedure_type_id, "import-pdf");
    }
    assert_eq!(written.groups[0].lines.len(), 2);
    Ok(())
}

fn split_line(
    amount: i64,
) -> crate::use_cases::fund_payment_reconciliation::fund_pdf_codec::NormalizedPdfLine {
    crate::use_cases::fund_payment_reconciliation::fund_pdf_codec::NormalizedPdfLine {
        line_index: 0,
        payment_date: NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
        invoice_number: "F-1".to_string(),
        fund_name: "CPAM n° 75".to_string(),
        patient_name: "Nom Prenom".to_string(),
        ssn: "1234567890123".to_string(),
        nature: "SEANCE".to_string(),
        procedure_start_date: NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
        procedure_end_date: NaiveDate::from_ymd_opt(2026, 1, 31).unwrap(),
        is_period: true,
        amount,
    }
}

fn split_part(date: &str, amount: i64) -> SplitPart {
    SplitPart {
        procedure_date: date.to_string(),
        billed_amount: Some(amount),
    }
}

/// FPA-257 — a line split into two parts creates two "Import" procedures
/// of one new patient, each with its part's date and amount, both in the
/// line's group.
#[tokio::test]
async fn test_fpa_257_a_split_line_creates_one_procedure_per_part() -> anyhow::Result<()> {
    let mut fund_repo = MockFundRepository::new();
    fund_repo.expect_read_all_funds().returning(|| Ok(vec![]));
    let mut procedure_repo = MockProcedureRepository::new();
    procedure_repo
        .expect_read_procedure()
        .returning(|_| Ok(None));
    let manager = Arc::new(RecordingManager::default());
    let orchestrator = make_orchestrator_on(
        manager.clone(),
        fund_repo,
        MockFundPaymentRepository::new(),
        procedure_repo,
    );
    let split = AutoCorrection::SplitIntoProcedures {
        line: split_line(70_000),
        parts: vec![
            split_part("2026-01-10", 40_000),
            split_part("2026-01-17", 30_000),
        ],
    };

    orchestrator
        .create_multiple_with_auto_corrections(
            vec![candidate("CPAM n° 75", 70_000, &[])],
            vec![split],
            patient_service_finding_nobody(),
        )
        .await?;

    let written = manager.committed().expect("committed");
    assert_eq!(written.patients.len(), 1);
    let created: Vec<(NaiveDate, i64)> = written
        .procedures
        .iter()
        .map(|procedure| (procedure.procedure_date, procedure.billed_amount))
        .collect();
    assert_eq!(
        created,
        vec![
            (NaiveDate::from_ymd_opt(2026, 1, 10).unwrap(), 40_000),
            (NaiveDate::from_ymd_opt(2026, 1, 17).unwrap(), 30_000),
        ]
    );
    for procedure in &written.procedures {
        assert_eq!(procedure.patient_id, written.patients[0].id);
        assert_eq!(procedure.procedure_type_id, "import-pdf");
    }
    assert_eq!(written.groups[0].lines.len(), 2);
    Ok(())
}

/// FPA-258 — a split that does not add up is refused at validation too,
/// and nothing is written.
#[tokio::test]
async fn fpa_258_an_unbalanced_split_is_refused_at_validation() {
    let mut fund_repo = MockFundRepository::new();
    fund_repo.expect_read_all_funds().returning(|| Ok(vec![]));
    let mut procedure_repo = MockProcedureRepository::new();
    procedure_repo
        .expect_read_procedure()
        .returning(|_| Ok(None));
    let manager = Arc::new(RecordingManager::default());
    let orchestrator = make_orchestrator_on(
        manager.clone(),
        fund_repo,
        MockFundPaymentRepository::new(),
        procedure_repo,
    );
    let split = AutoCorrection::SplitIntoProcedures {
        line: split_line(70_000),
        parts: vec![split_part("2026-01-10", 40_000)],
    };

    let result = orchestrator
        .create_multiple_with_auto_corrections(
            vec![candidate("CPAM n° 75", 70_000, &[])],
            vec![split],
            patient_service_finding_nobody(),
        )
        .await;

    assert!(matches!(
        result,
        Err(FundPaymentReconciliationError::Task(
            FundPaymentReconciliationTask::SplitInvalid { .. }
        ))
    ));
    assert!(manager.committed().is_none());
}

/// FPA-240 and FPA-230 — a linked procedure joins its group and its
/// patient takes the SSN of the PDF; a date correction moves the procedure
/// to the date of the PDF.
#[tokio::test]
async fn test_fpa_240_fpa_230_a_link_gives_the_ssn_and_a_date_correction_the_date(
) -> anyhow::Result<()> {
    use crate::context::patient::test_helpers::make_patient_with_id;
    use crate::context::patient::{MockPatientRepository, PatientService};
    let mut fund_repo = MockFundRepository::new();
    fund_repo.expect_read_all_funds().returning(|| Ok(vec![]));
    let mut procedure_repo = MockProcedureRepository::new();
    procedure_repo
        .expect_read_procedures_by_ids()
        .returning(|ids| Ok(ids.iter().map(|id| created_procedure(id, 50_000)).collect()));
    procedure_repo
        .expect_read_procedures_by_patient_ids()
        .returning(|_| Ok(vec![]));
    procedure_repo
        .expect_read_procedure()
        .returning(|_| Ok(None));
    let mut patient_repo = MockPatientRepository::new();
    patient_repo
        .expect_read_patients_by_ids()
        .returning(|ids| Ok(ids.iter().map(|id| make_patient_with_id(id)).collect()));
    patient_repo
        .expect_find_patients_by_ssns()
        .returning(|_| Ok(vec![]));
    let patient_service = Arc::new(PatientService::new(
        Arc::new(patient_repo),
        Arc::new(EventBus::new()),
    ));
    let manager = Arc::new(RecordingManager::default());
    let orchestrator = make_orchestrator_on(
        manager.clone(),
        fund_repo,
        MockFundPaymentRepository::new(),
        procedure_repo,
    );
    let pdf_date = NaiveDate::from_ymd_opt(2026, 1, 12).unwrap();

    orchestrator
        .create_multiple_with_auto_corrections(
            vec![candidate("CPAM n° 75", 100_000, &["dated"])],
            vec![
                AutoCorrection::DateMismatch {
                    procedure_id: "dated".to_string(),
                    pdf_date,
                },
                AutoCorrection::LinkProcedure {
                    line_index: 0,
                    procedure_id: "linked".to_string(),
                    pdf_ssn: "2222222222222".to_string(),
                    pdf_fund_label: "CPAM n° 75".to_string(),
                    pdf_amount: 50_000,
                    payment_date: NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
                },
                AutoCorrection::FundMismatch {
                    procedure_id: "linked".to_string(),
                    pdf_fund_label: "CPAM n° 75".to_string(),
                },
            ],
            patient_service,
        )
        .await?;

    let written = manager.committed().expect("committed");
    assert_eq!(written.patients_updated.len(), 1);
    assert_eq!(
        written.patients_updated[0].ssn.as_deref(),
        Some("2222222222222")
    );
    let lines: Vec<&str> = written.groups[0]
        .lines
        .iter()
        .map(|line| line.procedure_id.as_str())
        .collect();
    assert_eq!(lines, vec!["dated", "linked"]);
    let dated = written
        .procedures_updated
        .iter()
        .find(|procedure| procedure.id == "dated")
        .expect("the corrected procedure");
    assert_eq!(dated.procedure_date, pdf_date);
    assert_eq!(dated.payment_status, ProcedureStatus::Reconciled);
    Ok(())
}

/// FPA-076 — when the unit of work fails, the validation is refused as a
/// whole: nothing is committed, and the error is a database error.
#[tokio::test]
async fn test_fpa_076_a_validation_whose_unit_of_work_fails_writes_nothing() {
    let (fund_repo, procedure_repo, candidates, corrections) = validation_with_corrections();
    let manager = Arc::new(RecordingManager {
        fail_on_commit: true,
        ..RecordingManager::default()
    });
    let orchestrator = make_orchestrator_on(
        manager.clone(),
        fund_repo,
        MockFundPaymentRepository::new(),
        procedure_repo,
    );

    let result = orchestrator
        .create_multiple_with_auto_corrections(
            candidates,
            corrections,
            patient_service_finding_nobody(),
        )
        .await;

    assert!(
        matches!(
            result,
            Err(FundPaymentReconciliationError::Task(
                FundPaymentReconciliationTask::DatabaseError
            ))
        ),
        "got: {result:?}"
    );
    assert!(manager.committed().is_none());
}

/// FPA-052 — `create_multiple_with_auto_corrections` plans nothing and writes
/// nothing when a payment is already imported: that check comes first. The
/// procedure and patient mocks have no expectation, so the first read of a
/// correction would crash the test, and nothing reaches the unit of work.
#[tokio::test]
async fn create_multiple_with_auto_corrections_bails_before_writes_on_a_payment_imported(
) -> anyhow::Result<()> {
    use crate::context::patient::{MockPatientRepository, PatientService};

    let mut fund_repo = MockFundRepository::new();
    fund_repo.expect_read_all_funds().returning(|| {
        Ok(vec![Fund::restore(
            "fund-1".to_string(),
            "75".to_string(),
            "75".to_string(),
        )])
    });

    let mut fund_payment_repo = MockFundPaymentRepository::new();
    fund_payment_repo
        .expect_find_equal_group_ids()
        .returning(|_, _, _| Ok(vec!["recorded".to_string()]));

    let procedure_repo = MockProcedureRepository::new();
    let patient_repo = MockPatientRepository::new();

    let orchestrator = make_orchestrator(fund_repo, fund_payment_repo, procedure_repo);
    let bus = Arc::new(EventBus::new());
    let patient_service = Arc::new(PatientService::new(Arc::new(patient_repo), bus));

    let result = orchestrator
        .create_multiple_with_auto_corrections(
            vec![candidate("CPAM n° 75", 75_000, &["proc-1"])],
            vec![AutoCorrection::AmountMismatch {
                procedure_id: "proc-1".to_string(),
                pdf_amount: 12_345,
            }],
            patient_service,
        )
        .await;

    assert!(
        matches!(
            result,
            Err(FundPaymentReconciliationError::Task(
                FundPaymentReconciliationTask::PaymentAlreadyImported
            ))
        ),
        "got: {result:?}",
    );
    Ok(())
}

/// FPA-211 (#392) — a procedure with a dispute staged takes no amount correction: the
/// pair is refused before anything is read. The mocks have no expectation,
/// so a read would crash the test, and nothing reaches the unit of work.
#[tokio::test]
async fn create_multiple_with_auto_corrections_refuses_a_disputed_amount_corrected(
) -> anyhow::Result<()> {
    use crate::context::patient::{MockPatientRepository, PatientService};

    let orchestrator = make_orchestrator(
        MockFundRepository::new(),
        MockFundPaymentRepository::new(),
        MockProcedureRepository::new(),
    );
    let bus = Arc::new(EventBus::new());
    let patient_service = Arc::new(PatientService::new(
        Arc::new(MockPatientRepository::new()),
        bus,
    ));

    let result = orchestrator
        .create_multiple_with_auto_corrections(
            vec![candidate("CPAM n° 75", 40_000, &["proc-1"])],
            vec![
                AutoCorrection::DisputeAmount {
                    procedure_id: "proc-1".to_string(),
                    paid_amount: 40_000,
                },
                AutoCorrection::AmountMismatch {
                    procedure_id: "proc-1".to_string(),
                    pdf_amount: 40_000,
                },
            ],
            patient_service,
        )
        .await;

    assert!(
        matches!(
            &result,
            Err(FundPaymentReconciliationError::Task(
                FundPaymentReconciliationTask::DisputedAmountCorrected { procedure_id }
            )) if procedure_id == "proc-1"
        ),
        "got: {result:?}",
    );
    Ok(())
}

/// Validates one group whose procedure, billed 50 000, is disputed at `paid_amount`.
async fn validate_a_dispute(
    paid_amount: i64,
) -> (
    Result<Vec<FundPaymentGroup>, FundPaymentReconciliationError>,
    Arc<RecordingManager>,
) {
    let mut fund_repo = MockFundRepository::new();
    fund_repo.expect_read_all_funds().returning(|| Ok(vec![]));
    let mut procedure_repo = MockProcedureRepository::new();
    procedure_repo
        .expect_read_procedures_by_ids()
        .returning(|_| Ok(vec![created_procedure("proc-1", 50_000)]));
    procedure_repo
        .expect_read_procedure()
        .returning(|_| Ok(None));
    let manager = Arc::new(RecordingManager::default());
    let orchestrator = make_orchestrator_on(
        manager.clone(),
        fund_repo,
        MockFundPaymentRepository::new(),
        procedure_repo,
    );
    let mut disputed = candidate("CPAM n° 75", 40_000, &["proc-1"]);
    // A dispute out of range is refused first, though the line has another amount (FPA-301).
    if (0..50_000).contains(&paid_amount) {
        disputed.lines = vec![line_of_january(paid_amount, &["proc-1"])];
    }
    let result = orchestrator
        .create_multiple_with_auto_corrections(
            vec![disputed],
            vec![AutoCorrection::DisputeAmount {
                procedure_id: "proc-1".to_string(),
                paid_amount,
            }],
            patient_service_finding_nobody(),
        )
        .await;
    (result, manager)
}

fn is_out_of_range(result: &Result<Vec<FundPaymentGroup>, FundPaymentReconciliationError>) -> bool {
    matches!(
        result,
        Err(FundPaymentReconciliationError::Task(
            FundPaymentReconciliationTask::DisputedAmountOutOfRange { procedure_id }
        )) if procedure_id == "proc-1"
    )
}

/// FPA-212 (ticket #424) — a dispute at or above the billed amount is refused; nothing is written.
#[tokio::test]
async fn test_fpa_212_a_dispute_at_or_above_the_billed_amount_is_refused() {
    for paid_amount in [50_000, 50_001] {
        let (result, manager) = validate_a_dispute(paid_amount).await;
        assert!(is_out_of_range(&result), "paid {paid_amount}: {result:?}");
        assert!(manager.committed().is_none());
    }
}

/// FPA-212 (ticket #424) — a dispute below zero is refused; nothing is written.
#[tokio::test]
async fn test_fpa_212_a_dispute_below_zero_is_refused() {
    let (result, manager) = validate_a_dispute(-1).await;
    assert!(is_out_of_range(&result), "got: {result:?}");
    assert!(manager.committed().is_none());
}

/// FPA-212 (ticket #424) — zero and an amount below the billed one are disputes.
#[tokio::test]
async fn test_fpa_212_a_dispute_from_zero_to_below_the_billed_amount_is_recorded() {
    for paid_amount in [0, 49_999] {
        let (result, manager) = validate_a_dispute(paid_amount).await;
        assert!(result.is_ok(), "paid {paid_amount}: {result:?}");
        let written = manager.committed().expect("committed");
        let disputed = &written.procedures_updated[0];
        assert_eq!(
            disputed.payment_status,
            ProcedureStatus::PartiallyReconciled
        );
        assert_eq!(disputed.paid_amount, Some(paid_amount));
        assert_eq!(disputed.billed_amount, 50_000);
    }
}

/// `verify_created_groups` short-circuits on an empty slice without
/// touching any repository — important because the orchestrator emits
/// the integrity check unconditionally at the end of the batch flow.
#[tokio::test]
async fn verify_created_groups_empty_list_is_noop() {
    let orchestrator = make_orchestrator(
        MockFundRepository::new(),
        MockFundPaymentRepository::new(),
        MockProcedureRepository::new(),
    );
    orchestrator.verify_created_groups(&[]).await;
}
