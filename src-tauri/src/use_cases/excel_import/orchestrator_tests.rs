use super::*;
use std::sync::Mutex;

use crate::context::bank::{
    BankEntryService, MockBankAccountRepository, MockBankEntryLinkRepository,
    MockBankEntryRepository,
};
use crate::context::fund::{
    FundPaymentService, FundService, MockFundPaymentRepository, MockFundRepository,
};
use crate::context::patient::{MockPatientRepository, PatientService};
use crate::context::procedure::{
    MockProcedureRefundRepository, MockProcedureRepository, MockProcedureTypeRepository,
    PaymentMethod, ProcedureService, ProcedureStatus, ProcedureType,
};
use crate::shared::event_bus::EventBus;
use crate::use_cases::excel_import::dto::{ImportOutcome, LeftOut};
use crate::use_cases::excel_import::excel_codec::{
    ExcelFund, ExcelPatient, ExcelProcedure, ParsingIssues, SkipReason, SkippedRow,
};
use crate::use_cases::excel_import::sheets_to_import::every_deletion;
use crate::use_cases::excel_import::uow::{ExcelImportOperation, ExcelImportUnitOfWork};

/// What the orchestrator asked the unit of work to write.
#[derive(Default)]
struct Writes {
    months_cleared: Vec<String>,
    procedures: usize,
    /// EXI-180 — every write, in the order the import made it.
    log: Vec<&'static str>,
}

/// The test double of the manager: records the writes, or refuses them.
struct FakeTransactionManager {
    writes: Arc<Mutex<Writes>>,
    deleted_per_month: u64,
    fails: bool,
}

struct FakeUnitOfWork {
    writes: Arc<Mutex<Writes>>,
    deleted_per_month: u64,
    fails: bool,
}

impl FakeUnitOfWork {
    fn check(&self) -> anyhow::Result<()> {
        if self.fails {
            anyhow::bail!("db down");
        }
        Ok(())
    }
}

#[async_trait::async_trait]
impl ExcelImportUnitOfWork for FakeUnitOfWork {
    async fn insert_patient(&mut self, _: &Patient) -> anyhow::Result<()> {
        self.check()?;
        self.writes.lock().unwrap().log.push("patient");
        Ok(())
    }
    async fn insert_fund(&mut self, _: &Fund) -> anyhow::Result<()> {
        self.check()?;
        self.writes.lock().unwrap().log.push("fund");
        Ok(())
    }
    async fn delete_procedures_of_month(&mut self, month: &str) -> anyhow::Result<u64> {
        self.check()?;
        self.writes.lock().unwrap().log.push("delete");
        self.writes
            .lock()
            .unwrap()
            .months_cleared
            .push(month.to_string());
        Ok(self.deleted_per_month)
    }
    async fn insert_procedure(
        &mut self,
        _: &crate::context::procedure::Procedure,
    ) -> anyhow::Result<()> {
        self.check()?;
        let mut writes = self.writes.lock().unwrap();
        writes.procedures += 1;
        writes.log.push("procedure");
        Ok(())
    }
    async fn update_patient(&mut self, _: &Patient) -> anyhow::Result<()> {
        self.check()?;
        self.writes.lock().unwrap().log.push("tracking");
        Ok(())
    }
}

#[async_trait::async_trait]
impl ExcelImportTransactionManager for FakeTransactionManager {
    async fn run(&self, operation: ExcelImportOperation) -> anyhow::Result<()> {
        let mut uow = FakeUnitOfWork {
            writes: self.writes.clone(),
            deleted_per_month: self.deleted_per_month,
            fails: self.fails,
        };
        operation(&mut uow).await
    }
}

struct OrchestratorMocks {
    patient_repo: MockPatientRepository,
    fund_repo: MockFundRepository,
    proc_repo: MockProcedureRepository,
    /// EXI-151 — the types the import checks the mapping against.
    type_repo: MockProcedureTypeRepository,
    writes: Arc<Mutex<Writes>>,
    deleted_per_month: u64,
    writes_fail: bool,
}

/// EXI-151 — every type a test maps exists, unless the test says otherwise.
fn type_repo_holding_every_type() -> MockProcedureTypeRepository {
    let mut mock = MockProcedureTypeRepository::new();
    mock.expect_read_procedure_type().returning(|id| {
        Ok(Some(ProcedureType::restore(
            id.to_string(),
            "Type".to_string(),
            10000,
            None,
        )))
    });
    mock
}

fn fund_repo_with_no_fund() -> MockFundRepository {
    let mut mock = MockFundRepository::new();
    mock.expect_read_all_funds().returning(|| Ok(vec![]));
    mock
}

impl Default for OrchestratorMocks {
    fn default() -> Self {
        Self {
            patient_repo: MockPatientRepository::new(),
            fund_repo: fund_repo_with_no_fund(),
            proc_repo: MockProcedureRepository::new(),
            type_repo: type_repo_holding_every_type(),
            writes: Arc::default(),
            deleted_per_month: 0,
            writes_fail: false,
        }
    }
}

fn make_orchestrator(mocks: OrchestratorMocks) -> ExcelImportOrchestrator {
    let bus = Arc::new(EventBus::new());
    let patient_svc = Arc::new(PatientService::new(
        Arc::new(mocks.patient_repo),
        bus.clone(),
    ));
    let fund_svc = Arc::new(FundService::new(Arc::new(mocks.fund_repo), bus.clone()));
    let proc_svc = Arc::new(ProcedureService::new(
        Arc::new(mocks.proc_repo),
        bus.clone(),
    ));
    let blocked_month_reader = blocked_month_reader(proc_svc.clone(), &bus);
    ExcelImportOrchestrator::new(
        patient_svc,
        fund_svc,
        proc_svc,
        Arc::new(ProcedureTypeService::new(
            Arc::new(mocks.type_repo),
            bus.clone(),
        )),
        blocked_month_reader,
        Arc::new(FakeTransactionManager {
            writes: mocks.writes,
            deleted_per_month: mocks.deleted_per_month,
            fails: mocks.writes_fail,
        }),
    )
}

/// A procedure a fund paid, dated in January 2026: it blocks its month (EXI-160).
fn paid_in_january() -> Procedure {
    Procedure::new(
        "patient-1".to_string(),
        None,
        "type-1".to_string(),
        chrono::NaiveDate::from_ymd_opt(2026, 1, 10).expect("a real date"),
        76_800,
        PaymentMethod::None,
        None,
        None,
        Some(76_800),
        ProcedureStatus::FundPaid,
    )
    .expect("a valid procedure")
}

/// Reads the blocking procedures from the mock; nothing is recorded around them.
fn blocked_month_reader(
    procedures: Arc<ProcedureService>,
    bus: &Arc<EventBus>,
) -> BlockedMonthReader {
    let mut patients = MockPatientRepository::new();
    patients.expect_read_all_patients().returning(|| Ok(vec![]));
    let mut funds = MockFundRepository::new();
    funds.expect_read_all_funds().returning(|| Ok(vec![]));
    let mut payments = MockFundPaymentRepository::new();
    payments.expect_read_all_groups().returning(|| Ok(vec![]));
    let mut entries = MockBankEntryRepository::new();
    entries.expect_read_all_transfers().returning(|| Ok(vec![]));
    let mut links = MockBankEntryLinkRepository::new();
    links
        .expect_find_entries_of_fund_groups()
        .returning(|_| Ok(vec![]));
    links
        .expect_find_entries_of_procedures()
        .returning(|_| Ok(vec![]));
    let mut refunds = MockProcedureRefundRepository::new();
    refunds
        .expect_find_by_procedures()
        .returning(|_| Ok(vec![]));
    BlockedMonthReader {
        procedures,
        patients: Arc::new(PatientService::new(Arc::new(patients), bus.clone())),
        funds: Arc::new(FundService::new(Arc::new(funds), bus.clone())),
        payments: Arc::new(FundPaymentService::new(Arc::new(payments), bus.clone())),
        bank_entries: Arc::new(BankEntryService::new(
            Arc::new(entries),
            Arc::new(MockBankAccountRepository::new()),
            bus.clone(),
        )),
        bank_links: Arc::new(links),
        refunds: Arc::new(refunds),
    }
}

fn refused(sheet: &str, reason: RefusedSheetReason) -> Vec<RefusedSheet> {
    vec![RefusedSheet {
        sheet: sheet.to_string(),
        reason,
    }]
}

fn empty_parse_result() -> ParseExcelResponse {
    ParseExcelResponse {
        patients_listed: true,
        row_ssns: vec![],
        sheets: vec![],
        patients: vec![],
        funds: vec![],
        procedures: vec![],
        total_records: 0,
        parsing_issues: ParsingIssues {
            skipped_rows: vec![],
            missing_sheets: vec![],
            unread_sheets: vec![],
        },
    }
}

/// EXI-220 — the import answers the whole report, what the parse found included.
#[tokio::test]
async fn exi_220_an_import_reports_what_the_parse_skipped_and_missed() {
    let skipped = SkippedRow {
        sheet: "Secu".to_string(),
        row_number: 4,
        patient_name: None,
        reason: SkipReason::MissingFundName,
    };
    let mut parse_result = empty_parse_result();
    parse_result.parsing_issues = ParsingIssues {
        skipped_rows: vec![skipped.clone()],
        missing_sheets: vec!["Déc".to_string()],
        unread_sheets: vec![],
    };

    let result = make_orchestrator(OrchestratorMocks::default())
        .execute_import(parse_result, HashMap::new(), vec![], every_deletion())
        .await
        .unwrap();

    assert_eq!(result.skipped_rows, vec![skipped]);
    assert_eq!(result.missing_sheets, vec!["Déc".to_string()]);
    // EXI-212, EXI-213 — the line counts, the month the workbook does not hold does not.
    assert_eq!(
        result.left_out,
        LeftOut {
            lines: 1,
            ..LeftOut::default()
        }
    );
    assert_eq!(result.outcome, ImportOutcome::Partial);
}

#[tokio::test]
async fn execute_import_empty_input_returns_all_zeros() {
    let orchestrator = make_orchestrator(OrchestratorMocks::default());

    let result = orchestrator
        .execute_import(
            empty_parse_result(),
            HashMap::new(),
            vec![],
            every_deletion(),
        )
        .await
        .unwrap();

    assert_eq!(result.patients_created, 0);
    assert_eq!(result.patients_reused, 0);
    assert_eq!(result.funds_created, 0);
    assert_eq!(result.funds_reused, 0);
    assert_eq!(result.procedures_created, 0);
    assert_eq!(result.procedures_skipped, 0);
    assert_eq!(result.months_imported, 0);
    assert!(result.refused_sheets.is_empty());
}

#[tokio::test]
async fn execute_import_reuses_existing_patient_by_ssn() {
    let mut patient_repo = MockPatientRepository::new();
    patient_repo.expect_read_all_patients().returning(|| {
        Ok(vec![crate::context::patient::Patient::restore(
            "existing-id".to_string(),
            false,
            Some("Marie Dupont".to_string()),
            Some("1234567890123".to_string()),
            None,
            None,
            None,
            None,
        )])
    });

    let mut parse_result = empty_parse_result();
    parse_result.patients = vec![ExcelPatient {
        temp_id: "tmp-1".to_string(),
        name: "Marie Dupont".to_string(),
        ssn: "1234567890123".to_string(),
        latest_fund: None,
    }];

    let orchestrator = make_orchestrator(OrchestratorMocks {
        patient_repo,
        ..Default::default()
    });
    let result = orchestrator
        .execute_import(parse_result, HashMap::new(), vec![], every_deletion())
        .await
        .unwrap();

    assert_eq!(result.patients_reused, 1);
    assert_eq!(result.patients_created, 0);
}

/// EXI-080 — when the excel row has no SSN, the orchestrator falls back
/// to a case-insensitive name lookup and reuses the match instead of
/// creating a duplicate. Regression guard for the "re-import stacks
/// blank-SSN patients month after month" bug.
#[tokio::test]
async fn execute_import_with_empty_ssn_reuses_patient_by_name() {
    let mut patient_repo = MockPatientRepository::new();
    patient_repo.expect_read_all_patients().returning(|| {
        Ok(vec![crate::context::patient::Patient::restore(
            "existing-id".to_string(),
            false,
            Some("Marie Dupont".to_string()),
            None,
            None,
            None,
            None,
            None,
        )])
    });

    let mut parse_result = empty_parse_result();
    parse_result.patients = vec![ExcelPatient {
        temp_id: "tmp-1".to_string(),
        name: "Marie Dupont".to_string(),
        ssn: String::new(),
        latest_fund: None,
    }];

    let orchestrator = make_orchestrator(OrchestratorMocks {
        patient_repo,
        ..Default::default()
    });
    let result = orchestrator
        .execute_import(parse_result, HashMap::new(), vec![], every_deletion())
        .await
        .unwrap();

    assert_eq!(result.patients_reused, 1);
    assert_eq!(result.patients_created, 0);
}

/// EXI-080 — when the excel row has no SSN and no name match exists in
/// the DB, a new blank-SSN patient is created.
#[tokio::test]
async fn execute_import_with_empty_ssn_creates_new_when_name_not_in_db() {
    let mut patient_repo = MockPatientRepository::new();
    patient_repo
        .expect_read_all_patients()
        .returning(|| Ok(vec![]));

    let mut parse_result = empty_parse_result();
    parse_result.patients = vec![ExcelPatient {
        temp_id: "tmp-1".to_string(),
        name: "Brand New".to_string(),
        ssn: String::new(),
        latest_fund: None,
    }];

    let orchestrator = make_orchestrator(OrchestratorMocks {
        patient_repo,
        ..Default::default()
    });
    let result = orchestrator
        .execute_import(parse_result, HashMap::new(), vec![], every_deletion())
        .await
        .unwrap();

    assert_eq!(result.patients_created, 1);
    assert_eq!(result.patients_reused, 0);
}

#[tokio::test]
async fn execute_import_creates_new_patient_when_not_found() {
    let mut patient_repo = MockPatientRepository::new();
    patient_repo
        .expect_read_all_patients()
        .returning(|| Ok(vec![]));

    let mut parse_result = empty_parse_result();
    parse_result.patients = vec![ExcelPatient {
        temp_id: "tmp-1".to_string(),
        name: "New Patient".to_string(),
        ssn: "9876543210987".to_string(),
        latest_fund: None,
    }];

    let orchestrator = make_orchestrator(OrchestratorMocks {
        patient_repo,
        ..Default::default()
    });
    let result = orchestrator
        .execute_import(parse_result, HashMap::new(), vec![], every_deletion())
        .await
        .unwrap();

    assert_eq!(result.patients_created, 1);
    assert_eq!(result.patients_reused, 0);
}

#[tokio::test]
async fn execute_import_reuses_existing_fund() {
    let mut fund_repo = MockFundRepository::new();
    fund_repo.expect_read_all_funds().returning(|| {
        Ok(vec![crate::context::fund::Fund::restore(
            "existing-fund-id".to_string(),
            "75".to_string(),
            "CPAM 75".to_string(),
        )])
    });

    let mut parse_result = empty_parse_result();
    parse_result.funds = vec![ExcelFund {
        temp_id: "fund-tmp-1".to_string(),
        fund_identifier: "75".to_string(),
        fund_name: "CPAM 75".to_string(),
        fund_address: None,
    }];

    let orchestrator = make_orchestrator(OrchestratorMocks {
        fund_repo,
        ..Default::default()
    });
    let result = orchestrator
        .execute_import(parse_result, HashMap::new(), vec![], every_deletion())
        .await
        .unwrap();

    assert_eq!(result.funds_reused, 1);
    assert_eq!(result.funds_created, 0);
}

#[tokio::test]
async fn execute_import_skips_blocked_month() {
    let mut proc_repo = MockProcedureRepository::new();
    proc_repo
        .expect_find_blocking_in_months()
        .returning(|_| Ok(vec![paid_in_january()]));
    proc_repo
        .expect_read_procedures_by_ids()
        .returning(|_| Ok(vec![]));

    // A well-formed procedure anchors workbook_year so block-check runs.
    // The row is refused with its blocked sheet: only refused_sheets is asserted here.
    let mut parse_result = empty_parse_result();
    parse_result.procedures = vec![ExcelProcedure {
        patient_name: "Claire Exemple".to_string(),
        patient_temp_id: "tmp-anchor".to_string(),
        fund_temp_id: None,
        procedure_type_tmp_id: "type-anchor".to_string(),
        amount: 0,
        procedure_date: "2026-01-15".to_string(),
        sheet_month: "Jan".to_string(),
        payment_method: None,
        confirmed_payment_date: None,
        paid_amount: None,
        awaited_amount: None,
        source_row: 2,
    }];

    let orchestrator = make_orchestrator(OrchestratorMocks {
        proc_repo,
        ..Default::default()
    });
    let result = orchestrator
        .execute_import(
            parse_result,
            HashMap::new(),
            vec!["Jan".to_string()],
            every_deletion(),
        )
        .await
        .unwrap();

    assert_eq!(result.months_imported, 0);
    assert_eq!(
        result.refused_sheets,
        refused("Jan", RefusedSheetReason::MonthBlocked)
    );
}

/// EXI-160: a row that would otherwise be imported (known patient, mapped type,
/// date in the sheet's month) is neither deleted nor recreated when its month is blocked.
#[tokio::test]
async fn debt_031_a_blocked_month_is_neither_deleted_nor_recreated() {
    let mut proc_repo = MockProcedureRepository::new();
    proc_repo
        .expect_find_blocking_in_months()
        .returning(|_| Ok(vec![paid_in_january()]));
    proc_repo
        .expect_read_procedures_by_ids()
        .returning(|_| Ok(vec![]));

    let mut patient_repo = MockPatientRepository::new();
    patient_repo.expect_read_all_patients().returning(|| {
        Ok(vec![crate::context::patient::Patient::restore(
            "patient-1".to_string(),
            false,
            Some("Test".to_string()),
            Some("1234".to_string()),
            None,
            None,
            None,
            None,
        )])
    });

    let mut parse_result = empty_parse_result();
    parse_result.patients = vec![ExcelPatient {
        temp_id: "tmp-1".to_string(),
        name: "Test".to_string(),
        ssn: "1234".to_string(),
        latest_fund: None,
    }];
    parse_result.procedures = vec![ExcelProcedure {
        patient_name: "Claire Exemple".to_string(),
        patient_temp_id: "tmp-1".to_string(),
        fund_temp_id: None,
        procedure_type_tmp_id: "type-1".to_string(),
        amount: 10000,
        procedure_date: "2026-01-15".to_string(),
        sheet_month: "Jan".to_string(),
        payment_method: None,
        confirmed_payment_date: None,
        paid_amount: None,
        awaited_amount: None,
        source_row: 2,
    }];

    let mut type_mapping = HashMap::new();
    type_mapping.insert("type-1".to_string(), "real-type-id".to_string());

    let writes: Arc<Mutex<Writes>> = Arc::default();
    let orchestrator = make_orchestrator(OrchestratorMocks {
        writes: writes.clone(),
        patient_repo,
        proc_repo,
        ..Default::default()
    });
    let result = orchestrator
        .execute_import(
            parse_result,
            type_mapping,
            vec!["Jan".to_string()],
            every_deletion(),
        )
        .await
        .unwrap();

    assert_eq!(result.months_imported, 0);
    assert_eq!(
        result.refused_sheets,
        refused("Jan", RefusedSheetReason::MonthBlocked)
    );
    assert_eq!(result.procedures_deleted, 0);
    assert_eq!(result.procedures_created, 0);
    let writes = writes.lock().unwrap();
    assert!(writes.months_cleared.is_empty());
    assert_eq!(writes.procedures, 0);
}

#[tokio::test]
async fn execute_import_skips_procedure_for_unresolved_patient() {
    let mut proc_repo = MockProcedureRepository::new();
    proc_repo
        .expect_find_blocking_in_months()
        .returning(|_| Ok(vec![]));
    proc_repo
        .expect_read_all_procedures()
        .returning(|| Ok(vec![]));

    let mut parse_result = empty_parse_result();
    parse_result.procedures = vec![ExcelProcedure {
        patient_name: "Claire Exemple".to_string(),
        patient_temp_id: "unknown-patient-tmp".to_string(),
        fund_temp_id: None,
        procedure_type_tmp_id: "type-1".to_string(),
        amount: 10000,
        procedure_date: "2026-01-15".to_string(),
        sheet_month: "Jan".to_string(),
        payment_method: None,
        confirmed_payment_date: None,
        paid_amount: None,
        awaited_amount: None,
        source_row: 2,
    }];

    let mut type_mapping = HashMap::new();
    type_mapping.insert("type-1".to_string(), "real-type-id".to_string());

    let orchestrator = make_orchestrator(OrchestratorMocks {
        proc_repo,
        ..Default::default()
    });
    let result = orchestrator
        .execute_import(
            parse_result,
            type_mapping,
            vec!["Jan".to_string()],
            every_deletion(),
        )
        .await
        .unwrap();

    assert_eq!(result.procedures_skipped, 1);
    assert_eq!(result.procedures_created, 0);
}

#[tokio::test]
async fn execute_import_creates_new_fund_when_not_found() {
    let mut fund_repo = MockFundRepository::new();
    fund_repo.expect_read_all_funds().returning(|| Ok(vec![]));

    let mut parse_result = empty_parse_result();
    parse_result.funds = vec![ExcelFund {
        temp_id: "fund-tmp-2".to_string(),
        fund_identifier: "59".to_string(),
        fund_name: "CPAM 59".to_string(),
        fund_address: None,
    }];

    let orchestrator = make_orchestrator(OrchestratorMocks {
        fund_repo,
        ..Default::default()
    });
    let result = orchestrator
        .execute_import(parse_result, HashMap::new(), vec![], every_deletion())
        .await
        .unwrap();

    assert_eq!(result.funds_created, 1);
    assert_eq!(result.funds_reused, 0);
}

#[tokio::test]
async fn execute_import_skips_procedure_for_unmapped_type() {
    let mut patient_repo = MockPatientRepository::new();
    patient_repo.expect_read_all_patients().returning(|| {
        Ok(vec![crate::context::patient::Patient::restore(
            "patient-1".to_string(),
            false,
            Some("Test".to_string()),
            Some("1234".to_string()),
            None,
            None,
            None,
            None,
        )])
    });

    let mut proc_repo = MockProcedureRepository::new();
    proc_repo
        .expect_find_blocking_in_months()
        .returning(|_| Ok(vec![]));
    proc_repo
        .expect_read_all_procedures()
        .returning(|| Ok(vec![]));

    let mut parse_result = empty_parse_result();
    parse_result.patients = vec![ExcelPatient {
        temp_id: "tmp-1".to_string(),
        name: "Test".to_string(),
        ssn: "1234".to_string(),
        latest_fund: None,
    }];
    parse_result.procedures = vec![ExcelProcedure {
        patient_name: "Claire Exemple".to_string(),
        patient_temp_id: "tmp-1".to_string(),
        fund_temp_id: None,
        procedure_type_tmp_id: "unmapped-type".to_string(),
        amount: 5000,
        procedure_date: "2026-02-15".to_string(),
        sheet_month: "Fév".to_string(),
        payment_method: None,
        confirmed_payment_date: None,
        paid_amount: None,
        awaited_amount: None,
        source_row: 3,
    }];

    let orchestrator = make_orchestrator(OrchestratorMocks {
        patient_repo,
        proc_repo,
        ..Default::default()
    });
    let result = orchestrator
        .execute_import(
            parse_result,
            HashMap::new(),
            vec!["Fév".to_string()],
            every_deletion(),
        )
        .await
        .unwrap();

    assert_eq!(result.procedures_skipped, 1);
    assert_eq!(result.procedures_created, 0);
    // EXI-290 (#621): the row is reported with its amount.
    assert_eq!(
        result.skipped_rows,
        vec![SkippedRow {
            sheet: "Fév".to_string(),
            row_number: 3,
            patient_name: Some("Claire Exemple".to_string()),
            reason: SkipReason::UnmappedAmount { amount: 5000 },
        }]
    );
}

// ── EXI-270 — Sheet-based filter ──────────────────────────────────────────

/// EXI-270: a procedure row whose `sheet_month` is NOT in `selected_sheets`
/// is silently skipped — it never reaches the validation gates.
#[tokio::test]
async fn exi_270_row_excluded_when_sheet_not_selected() {
    let mut proc_repo = MockProcedureRepository::new();
    proc_repo
        .expect_find_blocking_in_months()
        .returning(|_| Ok(vec![]));
    proc_repo
        .expect_read_all_procedures()
        .returning(|| Ok(vec![]));

    let mut parse_result = empty_parse_result();
    // Row is from "Fév" but only "Jan" is selected — must be skipped.
    parse_result.procedures = vec![ExcelProcedure {
        patient_name: "Claire Exemple".to_string(),
        patient_temp_id: "tmp-1".to_string(),
        fund_temp_id: None,
        procedure_type_tmp_id: "type-1".to_string(),
        amount: 10000,
        procedure_date: "2026-02-15".to_string(),
        sheet_month: "Fév".to_string(),
        payment_method: None,
        confirmed_payment_date: None,
        paid_amount: None,
        awaited_amount: None,
        source_row: 2,
    }];

    let orchestrator = make_orchestrator(OrchestratorMocks {
        proc_repo,
        ..Default::default()
    });
    let result = orchestrator
        .execute_import(
            parse_result,
            HashMap::new(),
            vec!["Jan".to_string()],
            every_deletion(),
        )
        .await
        .unwrap();

    assert_eq!(result.procedures_created, 0);
    assert_eq!(result.procedures_skipped, 1);
    // Sheet-filter skips are NOT execute-time gate failures — skipped_rows
    // must remain empty (only EXI-280/281 failures populate it).
    assert!(result.skipped_rows.is_empty());
}

/// EXI-270: a procedure row whose `sheet_month` IS in `selected_sheets`
/// continues past the sheet filter to the validation gates. With a valid
/// date and correct month it should not be silently swallowed.
/// (The test uses a patient that doesn't resolve, so the row reaches the
/// patient-resolution step — enough to confirm the sheet filter passed.)
#[tokio::test]
async fn exi_270_row_included_when_sheet_selected_continues_to_gates() {
    let mut proc_repo = MockProcedureRepository::new();
    proc_repo
        .expect_find_blocking_in_months()
        .returning(|_| Ok(vec![]));
    proc_repo
        .expect_read_all_procedures()
        .returning(|| Ok(vec![]));

    let mut parse_result = empty_parse_result();
    // Row is from "Jan" and "Jan" is selected — must pass the sheet filter.
    // No patient in map → skipped and reported by patient resolution,
    // not by EXI-270.
    parse_result.procedures = vec![ExcelProcedure {
        patient_name: "Claire Exemple".to_string(),
        patient_temp_id: "unknown-tmp".to_string(),
        fund_temp_id: None,
        procedure_type_tmp_id: "type-1".to_string(),
        amount: 10000,
        procedure_date: "2026-01-15".to_string(),
        sheet_month: "Jan".to_string(),
        payment_method: None,
        confirmed_payment_date: None,
        paid_amount: None,
        awaited_amount: None,
        source_row: 2,
    }];

    let orchestrator = make_orchestrator(OrchestratorMocks {
        proc_repo,
        ..Default::default()
    });
    let result = orchestrator
        .execute_import(
            parse_result,
            HashMap::new(),
            vec!["Jan".to_string()],
            every_deletion(),
        )
        .await
        .unwrap();

    // Row passed the sheet filter; patient resolution skipped it and
    // reports it (EXI-290, #621). Its amount has no mapping either: the
    // patient comes first in EXI-180's order, so one entry, for it.
    assert_eq!(result.procedures_skipped, 1);
    assert_eq!(
        result.skipped_rows,
        vec![SkippedRow {
            sheet: "Jan".to_string(),
            row_number: 2,
            patient_name: Some("Claire Exemple".to_string()),
            reason: SkipReason::PatientNotResolved,
        }]
    );
}

// ── EXI-280 — Execute-time date format validation ─────────────────────────

/// EXI-280: a malformed `procedure_date` (DD/MM/YYYY instead of YYYY-MM-DD)
/// causes the row to be skipped; a `SkippedRow` entry is pushed with the
/// raw cell text in the reason.
#[tokio::test]
async fn exi_280_malformed_procedure_date_skips_row_with_raw_text_in_reason() {
    let mut proc_repo = MockProcedureRepository::new();
    proc_repo
        .expect_find_blocking_in_months()
        .returning(|_| Ok(vec![]));
    proc_repo
        .expect_read_all_procedures()
        .returning(|| Ok(vec![]));

    let mut patient_repo = MockPatientRepository::new();
    patient_repo.expect_read_all_patients().returning(|| {
        Ok(vec![crate::context::patient::Patient::restore(
            "patient-1".to_string(),
            false,
            Some("Test".to_string()),
            Some("1234".to_string()),
            None,
            None,
            None,
            None,
        )])
    });

    let mut parse_result = empty_parse_result();
    parse_result.patients = vec![ExcelPatient {
        temp_id: "tmp-1".to_string(),
        name: "Test".to_string(),
        ssn: "1234".to_string(),
        latest_fund: None,
    }];
    // Malformed: DD/MM/YYYY is not the expected YYYY-MM-DD codec format.
    parse_result.procedures = vec![ExcelProcedure {
        patient_name: "Claire Exemple".to_string(),
        patient_temp_id: "tmp-1".to_string(),
        fund_temp_id: None,
        procedure_type_tmp_id: "type-1".to_string(),
        amount: 10000,
        procedure_date: "31/12/2026".to_string(),
        sheet_month: "Jan".to_string(),
        payment_method: None,
        confirmed_payment_date: None,
        paid_amount: None,
        awaited_amount: None,
        source_row: 5,
    }];

    let mut type_mapping = HashMap::new();
    type_mapping.insert("type-1".to_string(), "real-type-id".to_string());

    let orchestrator = make_orchestrator(OrchestratorMocks {
        patient_repo,
        proc_repo,
        ..Default::default()
    });
    let result = orchestrator
        .execute_import(
            parse_result,
            type_mapping,
            vec!["Jan".to_string()],
            every_deletion(),
        )
        .await
        .unwrap();

    assert_eq!(result.procedures_created, 0);
    assert_eq!(result.skipped_rows.len(), 1);
    let entry = &result.skipped_rows[0];
    assert_eq!(entry.sheet, "Jan");
    assert_eq!(entry.row_number, 5);
    // EXI-290: the raw cell text travels as the variant's payload.
    assert_eq!(
        entry.reason,
        SkipReason::InvalidProcedureDate {
            value: "31/12/2026".to_string()
        }
    );
}

/// EXI-280: a malformed `confirmed_payment_date` on an otherwise-valid row
/// also causes the row to be skipped and reported.
#[tokio::test]
async fn exi_280_malformed_confirmed_payment_date_skips_row_with_raw_text_in_reason() {
    let mut proc_repo = MockProcedureRepository::new();
    proc_repo
        .expect_find_blocking_in_months()
        .returning(|_| Ok(vec![]));
    proc_repo
        .expect_read_all_procedures()
        .returning(|| Ok(vec![]));

    let mut patient_repo = MockPatientRepository::new();
    patient_repo.expect_read_all_patients().returning(|| {
        Ok(vec![crate::context::patient::Patient::restore(
            "patient-1".to_string(),
            false,
            Some("Test".to_string()),
            Some("1234".to_string()),
            None,
            None,
            None,
            None,
        )])
    });

    let mut parse_result = empty_parse_result();
    parse_result.patients = vec![ExcelPatient {
        temp_id: "tmp-1".to_string(),
        name: "Test".to_string(),
        ssn: "1234".to_string(),
        latest_fund: None,
    }];
    parse_result.procedures = vec![ExcelProcedure {
        patient_name: "Claire Exemple".to_string(),
        patient_temp_id: "tmp-1".to_string(),
        fund_temp_id: None,
        procedure_type_tmp_id: "type-1".to_string(),
        amount: 10000,
        procedure_date: "2026-01-15".to_string(),
        sheet_month: "Jan".to_string(),
        payment_method: None,
        // Valid procedure_date but garbage confirmed_payment_date.
        confirmed_payment_date: Some("garbage".to_string()),
        paid_amount: None,
        awaited_amount: None,
        source_row: 7,
    }];

    let mut type_mapping = HashMap::new();
    type_mapping.insert("type-1".to_string(), "real-type-id".to_string());

    let orchestrator = make_orchestrator(OrchestratorMocks {
        patient_repo,
        proc_repo,
        ..Default::default()
    });
    let result = orchestrator
        .execute_import(
            parse_result,
            type_mapping,
            vec!["Jan".to_string()],
            every_deletion(),
        )
        .await
        .unwrap();

    assert_eq!(result.procedures_created, 0);
    assert_eq!(result.skipped_rows.len(), 1);
    let entry = &result.skipped_rows[0];
    assert_eq!(entry.sheet, "Jan");
    assert_eq!(entry.row_number, 7);
    // EXI-290: the raw cell text travels as the variant's payload.
    assert_eq!(
        entry.reason,
        SkipReason::InvalidConfirmedPaymentDate {
            value: "garbage".to_string()
        }
    );
}

/// EXI-280: `confirmed_payment_date = None` is NOT a gate failure — the
/// row must be accepted normally (no entry in skipped_rows).
#[tokio::test]
async fn exi_280_absent_confirmed_payment_date_is_not_a_failure() {
    let mut proc_repo = MockProcedureRepository::new();
    proc_repo
        .expect_find_blocking_in_months()
        .returning(|_| Ok(vec![]));
    proc_repo
        .expect_read_all_procedures()
        .returning(|| Ok(vec![]));

    let mut patient_repo = MockPatientRepository::new();
    patient_repo.expect_read_all_patients().returning(|| {
        Ok(vec![crate::context::patient::Patient::restore(
            "patient-1".to_string(),
            false,
            Some("Test".to_string()),
            Some("1234".to_string()),
            None,
            None,
            None,
            None,
        )])
    });

    patient_repo.expect_read_patients_by_ids().returning(|_| {
        Ok(vec![crate::context::patient::Patient::restore(
            "patient-1".to_string(),
            false,
            Some("Test".to_string()),
            Some("1234".to_string()),
            None,
            None,
            None,
            None,
        )])
    });

    let mut parse_result = empty_parse_result();
    parse_result.patients = vec![ExcelPatient {
        temp_id: "tmp-1".to_string(),
        name: "Test".to_string(),
        ssn: "1234".to_string(),
        latest_fund: None,
    }];
    parse_result.procedures = vec![ExcelProcedure {
        patient_name: "Claire Exemple".to_string(),
        patient_temp_id: "tmp-1".to_string(),
        fund_temp_id: None,
        procedure_type_tmp_id: "type-1".to_string(),
        amount: 10000,
        procedure_date: "2026-01-15".to_string(),
        sheet_month: "Jan".to_string(),
        payment_method: None,
        confirmed_payment_date: None,
        paid_amount: None,
        awaited_amount: None,
        source_row: 2,
    }];

    let mut type_mapping = HashMap::new();
    type_mapping.insert("type-1".to_string(), "real-type-id".to_string());

    let orchestrator = make_orchestrator(OrchestratorMocks {
        patient_repo,
        proc_repo,
        ..Default::default()
    });
    let result = orchestrator
        .execute_import(
            parse_result,
            type_mapping,
            vec!["Jan".to_string()],
            every_deletion(),
        )
        .await
        .unwrap();

    assert!(
        result.skipped_rows.is_empty(),
        "confirmed_payment_date=None must not produce a skipped_rows entry"
    );
}

// ── EXI-281 — Procedure date must match sheet's nominal month ─────────────

/// EXI-281: `procedure_date` in a different month from the sheet's nominal
/// month causes the row to be skipped; the parsed date appears in the reason.
#[tokio::test]
async fn exi_281_procedure_date_in_wrong_month_skips_row_with_parsed_date_in_reason() {
    let mut proc_repo = MockProcedureRepository::new();
    proc_repo
        .expect_find_blocking_in_months()
        .returning(|_| Ok(vec![]));
    proc_repo
        .expect_read_all_procedures()
        .returning(|| Ok(vec![]));

    let mut patient_repo = MockPatientRepository::new();
    patient_repo.expect_read_all_patients().returning(|| {
        Ok(vec![crate::context::patient::Patient::restore(
            "patient-1".to_string(),
            false,
            Some("Test".to_string()),
            Some("1234".to_string()),
            None,
            None,
            None,
            None,
        )])
    });

    let mut parse_result = empty_parse_result();
    parse_result.patients = vec![ExcelPatient {
        temp_id: "tmp-1".to_string(),
        name: "Test".to_string(),
        ssn: "1234".to_string(),
        latest_fund: None,
    }];
    // February date in a January sheet → EXI-281 mismatch.
    parse_result.procedures = vec![ExcelProcedure {
        patient_name: "Claire Exemple".to_string(),
        patient_temp_id: "tmp-1".to_string(),
        fund_temp_id: None,
        procedure_type_tmp_id: "type-1".to_string(),
        amount: 10000,
        procedure_date: "2026-02-15".to_string(),
        sheet_month: "Jan".to_string(),
        payment_method: None,
        confirmed_payment_date: None,
        paid_amount: None,
        awaited_amount: None,
        source_row: 4,
    }];

    let mut type_mapping = HashMap::new();
    type_mapping.insert("type-1".to_string(), "real-type-id".to_string());

    let orchestrator = make_orchestrator(OrchestratorMocks {
        patient_repo,
        proc_repo,
        ..Default::default()
    });
    let result = orchestrator
        .execute_import(
            parse_result,
            type_mapping,
            vec!["Jan".to_string()],
            every_deletion(),
        )
        .await
        .unwrap();

    assert_eq!(result.procedures_created, 0);
    assert_eq!(result.skipped_rows.len(), 1);
    let entry = &result.skipped_rows[0];
    assert_eq!(entry.sheet, "Jan");
    assert_eq!(entry.row_number, 4);
    // EXI-290: the parsed date travels as the variant's payload.
    assert_eq!(
        entry.reason,
        SkipReason::DateOutsideSheetMonth {
            date: "2026-02-15".to_string()
        }
    );
}

/// EXI-281: `procedure_date` in the CORRECT month for the sheet is accepted
/// (no entry in skipped_rows).
#[tokio::test]
async fn exi_281_procedure_date_in_correct_month_is_accepted() {
    let mut proc_repo = MockProcedureRepository::new();
    proc_repo
        .expect_find_blocking_in_months()
        .returning(|_| Ok(vec![]));
    proc_repo
        .expect_read_all_procedures()
        .returning(|| Ok(vec![]));

    let mut patient_repo = MockPatientRepository::new();
    patient_repo.expect_read_all_patients().returning(|| {
        Ok(vec![crate::context::patient::Patient::restore(
            "patient-1".to_string(),
            false,
            Some("Test".to_string()),
            Some("1234".to_string()),
            None,
            None,
            None,
            None,
        )])
    });

    patient_repo.expect_read_patients_by_ids().returning(|_| {
        Ok(vec![crate::context::patient::Patient::restore(
            "patient-1".to_string(),
            false,
            Some("Test".to_string()),
            Some("1234".to_string()),
            None,
            None,
            None,
            None,
        )])
    });

    let mut parse_result = empty_parse_result();
    parse_result.patients = vec![ExcelPatient {
        temp_id: "tmp-1".to_string(),
        name: "Test".to_string(),
        ssn: "1234".to_string(),
        latest_fund: None,
    }];
    // January date in a January sheet → EXI-281 passes.
    parse_result.procedures = vec![ExcelProcedure {
        patient_name: "Claire Exemple".to_string(),
        patient_temp_id: "tmp-1".to_string(),
        fund_temp_id: None,
        procedure_type_tmp_id: "type-1".to_string(),
        amount: 10000,
        procedure_date: "2026-01-15".to_string(),
        sheet_month: "Jan".to_string(),
        payment_method: None,
        confirmed_payment_date: None,
        paid_amount: None,
        awaited_amount: None,
        source_row: 2,
    }];

    let mut type_mapping = HashMap::new();
    type_mapping.insert("type-1".to_string(), "real-type-id".to_string());

    let orchestrator = make_orchestrator(OrchestratorMocks {
        patient_repo,
        proc_repo,
        ..Default::default()
    });
    let result = orchestrator
        .execute_import(
            parse_result,
            type_mapping,
            vec!["Jan".to_string()],
            every_deletion(),
        )
        .await
        .unwrap();

    assert!(
        result.skipped_rows.is_empty(),
        "correctly-dated row must not produce a skipped_rows entry"
    );
    assert_eq!(result.procedures_created, 1);
}

/// EXI-180 (#621): the writes go patients, funds, the months' deletes, the
/// procedures, then the tracking fields.
#[tokio::test]
async fn test_621_exi_180_the_writes_follow_the_execution_order() {
    let mut proc_repo = MockProcedureRepository::new();
    proc_repo
        .expect_find_blocking_in_months()
        .returning(|_| Ok(vec![]));
    proc_repo
        .expect_read_all_procedures()
        .returning(|| Ok(vec![]));
    let mut patient_repo = MockPatientRepository::new();
    patient_repo
        .expect_read_all_patients()
        .returning(|| Ok(vec![]));
    let mut fund_repo = MockFundRepository::new();
    fund_repo.expect_read_all_funds().returning(|| Ok(vec![]));

    let mut parse_result = empty_parse_result();
    parse_result.patients = vec![ExcelPatient {
        temp_id: "tmp-1".to_string(),
        name: "Test".to_string(),
        ssn: String::new(),
        latest_fund: None,
    }];
    parse_result.funds = vec![ExcelFund {
        temp_id: "tmp-fund".to_string(),
        fund_identifier: "59".to_string(),
        fund_name: "Caisse 59".to_string(),
        fund_address: None,
    }];
    parse_result.procedures = vec![ExcelProcedure {
        patient_name: "Claire Exemple".to_string(),
        patient_temp_id: "tmp-1".to_string(),
        fund_temp_id: Some("tmp-fund".to_string()),
        procedure_type_tmp_id: "type-1".to_string(),
        amount: 10000,
        procedure_date: "2026-01-15".to_string(),
        sheet_month: "Jan".to_string(),
        payment_method: None,
        confirmed_payment_date: None,
        paid_amount: None,
        awaited_amount: None,
        source_row: 2,
    }];
    let writes = Arc::new(Mutex::new(Writes::default()));

    let orchestrator = make_orchestrator(OrchestratorMocks {
        patient_repo,
        fund_repo,
        proc_repo,
        writes: writes.clone(),
        ..Default::default()
    });
    orchestrator
        .execute_import(
            parse_result,
            HashMap::from([("type-1".to_string(), "real-type-id".to_string())]),
            vec!["Jan".to_string()],
            every_deletion(),
        )
        .await
        .unwrap();

    assert_eq!(
        writes.lock().unwrap().log,
        vec!["patient", "fund", "delete", "procedure", "tracking"]
    );
}

/// EXI-281: `confirmed_payment_date` in a different month from the sheet is
/// NOT subject to the month-match constraint — the row must be accepted.
#[tokio::test]
async fn exi_281_confirmed_payment_date_different_month_is_still_accepted() {
    let mut proc_repo = MockProcedureRepository::new();
    proc_repo
        .expect_find_blocking_in_months()
        .returning(|_| Ok(vec![]));
    proc_repo
        .expect_read_all_procedures()
        .returning(|| Ok(vec![]));

    let mut patient_repo = MockPatientRepository::new();
    patient_repo.expect_read_all_patients().returning(|| {
        Ok(vec![crate::context::patient::Patient::restore(
            "patient-1".to_string(),
            false,
            Some("Test".to_string()),
            Some("1234".to_string()),
            None,
            None,
            None,
            None,
        )])
    });

    patient_repo.expect_read_patients_by_ids().returning(|_| {
        Ok(vec![crate::context::patient::Patient::restore(
            "patient-1".to_string(),
            false,
            Some("Test".to_string()),
            Some("1234".to_string()),
            None,
            None,
            None,
            None,
        )])
    });

    let mut parse_result = empty_parse_result();
    parse_result.patients = vec![ExcelPatient {
        temp_id: "tmp-1".to_string(),
        name: "Test".to_string(),
        ssn: "1234".to_string(),
        latest_fund: None,
    }];
    // procedure_date is January (matches "Jan" sheet), confirmed_payment_date
    // is March — different month, but EXI-281 must NOT apply to it.
    parse_result.procedures = vec![ExcelProcedure {
        patient_name: "Claire Exemple".to_string(),
        patient_temp_id: "tmp-1".to_string(),
        fund_temp_id: None,
        procedure_type_tmp_id: "type-1".to_string(),
        amount: 10000,
        procedure_date: "2026-01-15".to_string(),
        sheet_month: "Jan".to_string(),
        payment_method: None,
        confirmed_payment_date: Some("2026-03-20".to_string()),
        paid_amount: None,
        awaited_amount: None,
        source_row: 2,
    }];

    let mut type_mapping = HashMap::new();
    type_mapping.insert("type-1".to_string(), "real-type-id".to_string());

    let orchestrator = make_orchestrator(OrchestratorMocks {
        patient_repo,
        proc_repo,
        ..Default::default()
    });
    let result = orchestrator
        .execute_import(
            parse_result,
            type_mapping,
            vec!["Jan".to_string()],
            every_deletion(),
        )
        .await
        .unwrap();

    assert!(
        result.skipped_rows.is_empty(),
        "confirmed_payment_date in a different month must not trigger EXI-281"
    );
    assert_eq!(result.procedures_created, 1);
}

/// EXI-281 edge case: unknown sheet name (not in the canonical mapping)
/// must produce a soft skip — not a panic — with the sheet name in the reason.
#[tokio::test]
async fn exi_281_unknown_sheet_name_soft_skips_row_without_panic() {
    let mut proc_repo = MockProcedureRepository::new();
    proc_repo
        .expect_find_blocking_in_months()
        .returning(|_| Ok(vec![]));
    proc_repo
        .expect_read_all_procedures()
        .returning(|| Ok(vec![]));

    let mut patient_repo = MockPatientRepository::new();
    patient_repo.expect_read_all_patients().returning(|| {
        Ok(vec![crate::context::patient::Patient::restore(
            "patient-1".to_string(),
            false,
            Some("Test".to_string()),
            Some("1234".to_string()),
            None,
            None,
            None,
            None,
        )])
    });

    let mut parse_result = empty_parse_result();
    parse_result.patients = vec![ExcelPatient {
        temp_id: "tmp-1".to_string(),
        name: "Test".to_string(),
        ssn: "1234".to_string(),
        latest_fund: None,
    }];
    // Sheet name not in CANONICAL_SHEET_MONTH — must soft-skip, never panic.
    parse_result.procedures = vec![ExcelProcedure {
        patient_name: "Claire Exemple".to_string(),
        patient_temp_id: "tmp-1".to_string(),
        fund_temp_id: None,
        procedure_type_tmp_id: "type-1".to_string(),
        amount: 10000,
        procedure_date: "2026-01-15".to_string(),
        sheet_month: "UnknownSheet".to_string(),
        payment_method: None,
        confirmed_payment_date: None,
        paid_amount: None,
        awaited_amount: None,
        source_row: 3,
    }];

    let mut type_mapping = HashMap::new();
    type_mapping.insert("type-1".to_string(), "real-type-id".to_string());

    // selected_sheets must include the unknown sheet name so the sheet-filter
    // (EXI-270) passes and the row reaches the EXI-281 gate.
    let orchestrator = make_orchestrator(OrchestratorMocks {
        patient_repo,
        proc_repo,
        ..Default::default()
    });
    let result = orchestrator
        .execute_import(
            parse_result,
            type_mapping,
            vec!["UnknownSheet".to_string()],
            every_deletion(),
        )
        .await
        .unwrap();

    assert_eq!(result.procedures_created, 0);
    assert_eq!(result.skipped_rows.len(), 1);
    let entry = &result.skipped_rows[0];
    assert_eq!(entry.sheet, "UnknownSheet");
    assert_eq!(entry.row_number, 3);
    // The sheet name is carried by `entry.sheet` (asserted above); the
    // reason itself is the bare code.
    assert_eq!(entry.reason, SkipReason::UnknownSheetName);
}

// ── EXI-290 — Skip report shape ───────────────────────────────────────────

/// EXI-290: `skipped_rows` is empty when every row passes all gates.
#[tokio::test]
async fn exi_290_skipped_rows_empty_when_all_rows_pass() {
    let orchestrator = make_orchestrator(OrchestratorMocks::default());

    let result = orchestrator
        .execute_import(
            empty_parse_result(),
            HashMap::new(),
            vec![],
            every_deletion(),
        )
        .await
        .unwrap();

    assert!(
        result.skipped_rows.is_empty(),
        "skipped_rows must be empty when no rows fail any gate"
    );
}

/// EXI-290: `skipped_rows` count equals the total number of execute-time
/// gate failures — each failing row contributes exactly one entry, and the
/// count covers ALL EXI-280/281 failures in a single import.
#[tokio::test]
async fn exi_290_skipped_rows_count_covers_all_gate_failures() {
    let mut proc_repo = MockProcedureRepository::new();
    proc_repo
        .expect_find_blocking_in_months()
        .returning(|_| Ok(vec![]));
    proc_repo
        .expect_read_all_procedures()
        .returning(|| Ok(vec![]));

    let mut patient_repo = MockPatientRepository::new();
    patient_repo.expect_read_all_patients().returning(|| {
        Ok(vec![crate::context::patient::Patient::restore(
            "patient-1".to_string(),
            false,
            Some("Test".to_string()),
            Some("1234".to_string()),
            None,
            None,
            None,
            None,
        )])
    });

    let mut parse_result = empty_parse_result();
    parse_result.patients = vec![ExcelPatient {
        temp_id: "tmp-1".to_string(),
        name: "Test".to_string(),
        ssn: "1234".to_string(),
        latest_fund: None,
    }];
    // Two rows that both fail: one EXI-280 (bad date), one EXI-281 (wrong month).
    parse_result.procedures = vec![
        ExcelProcedure {
            patient_name: "Claire Exemple".to_string(),
            patient_temp_id: "tmp-1".to_string(),
            fund_temp_id: None,
            procedure_type_tmp_id: "type-1".to_string(),
            amount: 10000,
            procedure_date: "31/12/2026".to_string(), // EXI-280 failure
            sheet_month: "Jan".to_string(),
            payment_method: None,
            confirmed_payment_date: None,
            paid_amount: None,
            awaited_amount: None,
            source_row: 2,
        },
        ExcelProcedure {
            patient_name: "Claire Exemple".to_string(),
            patient_temp_id: "tmp-1".to_string(),
            fund_temp_id: None,
            procedure_type_tmp_id: "type-1".to_string(),
            amount: 10000,
            procedure_date: "2026-02-15".to_string(), // EXI-281 failure (Feb in Jan sheet)
            sheet_month: "Jan".to_string(),
            payment_method: None,
            confirmed_payment_date: None,
            paid_amount: None,
            awaited_amount: None,
            source_row: 3,
        },
    ];

    let mut type_mapping = HashMap::new();
    type_mapping.insert("type-1".to_string(), "real-type-id".to_string());

    let orchestrator = make_orchestrator(OrchestratorMocks {
        patient_repo,
        proc_repo,
        ..Default::default()
    });
    let result = orchestrator
        .execute_import(
            parse_result,
            type_mapping,
            vec!["Jan".to_string()],
            every_deletion(),
        )
        .await
        .unwrap();

    assert_eq!(
        result.skipped_rows.len(),
        2,
        "skipped_rows must contain one entry per execute-time gate failure"
    );
    assert_eq!(result.procedures_created, 0);
    // procedures_skipped counter must also reflect the two gate failures.
    assert_eq!(result.procedures_skipped, 2);
}

// ── Empty-workbook year-derivation edge case (plan §5 step 3) ────────────

/// When every row's `procedure_date` is malformed the orchestrator cannot
/// derive a workbook year. Block + delete steps must be entirely skipped
/// (no call to `find_blocking_in_months`, no month cleared),
/// the import must return successfully with `procedures_created = 0` and
/// the sheet refused for no accepted row (EXI-171), and every row must appear in `skipped_rows`.
#[tokio::test]
async fn empty_workbook_all_dates_malformed_skips_block_delete_returns_skip_report() {
    let mut patient_repo = MockPatientRepository::new();
    patient_repo.expect_read_all_patients().returning(|| {
        Ok(vec![crate::context::patient::Patient::restore(
            "patient-1".to_string(),
            false,
            Some("Test".to_string()),
            Some("1234".to_string()),
            None,
            None,
            None,
            None,
        )])
    });

    // Strict mock: find_blocking_in_months must NEVER be called
    // when workbook_year cannot be derived.
    let mut proc_repo = MockProcedureRepository::new();
    proc_repo.expect_find_blocking_in_months().times(0);

    let mut parse_result = empty_parse_result();
    parse_result.patients = vec![ExcelPatient {
        temp_id: "tmp-1".to_string(),
        name: "Test".to_string(),
        ssn: "1234".to_string(),
        latest_fund: None,
    }];
    // Every procedure has a malformed date — workbook_year cannot be derived.
    parse_result.procedures = vec![
        ExcelProcedure {
            patient_name: "Claire Exemple".to_string(),
            patient_temp_id: "tmp-1".to_string(),
            fund_temp_id: None,
            procedure_type_tmp_id: "type-1".to_string(),
            amount: 10000,
            procedure_date: "not-a-date".to_string(),
            sheet_month: "Jan".to_string(),
            payment_method: None,
            confirmed_payment_date: None,
            paid_amount: None,
            awaited_amount: None,
            source_row: 2,
        },
        ExcelProcedure {
            patient_name: "Claire Exemple".to_string(),
            patient_temp_id: "tmp-1".to_string(),
            fund_temp_id: None,
            procedure_type_tmp_id: "type-1".to_string(),
            amount: 20000,
            procedure_date: "also-bad".to_string(),
            sheet_month: "Jan".to_string(),
            payment_method: None,
            confirmed_payment_date: None,
            paid_amount: None,
            awaited_amount: None,
            source_row: 3,
        },
    ];

    let mut type_mapping = HashMap::new();
    type_mapping.insert("type-1".to_string(), "real-type-id".to_string());

    let writes: Arc<Mutex<Writes>> = Arc::default();
    let orchestrator = make_orchestrator(OrchestratorMocks {
        writes: writes.clone(),
        patient_repo,
        proc_repo,
        ..Default::default()
    });
    let result = orchestrator
        .execute_import(
            parse_result,
            type_mapping,
            vec!["Jan".to_string()],
            every_deletion(),
        )
        .await
        .unwrap();

    assert_eq!(result.procedures_created, 0);
    assert_eq!(
        result.refused_sheets,
        refused("Jan", RefusedSheetReason::NoAcceptedRow)
    );
    // All rows must be in skipped_rows (EXI-280 date parse failures).
    assert_eq!(result.skipped_rows.len(), 2);
    let writes = writes.lock().unwrap();
    assert!(writes.months_cleared.is_empty());
    assert_eq!(writes.procedures, 0);
}

/// Edge case: empty `parsed_data.procedures` (no procedures at all) — the
/// block + delete steps must be skipped and the import returns with all-zero
/// procedure counters and an empty `skipped_rows`.
#[tokio::test]
async fn empty_workbook_no_procedures_skips_block_delete_returns_zeros() {
    // Strict mock: block/delete must never be called on an empty procedures list.
    let mut proc_repo = MockProcedureRepository::new();
    proc_repo.expect_find_blocking_in_months().times(0);

    let writes: Arc<Mutex<Writes>> = Arc::default();
    let orchestrator = make_orchestrator(OrchestratorMocks {
        writes: writes.clone(),
        proc_repo,
        ..Default::default()
    });
    let result = orchestrator
        .execute_import(
            empty_parse_result(),
            HashMap::new(),
            vec!["Jan".to_string()],
            every_deletion(),
        )
        .await
        .unwrap();

    assert_eq!(result.procedures_created, 0);
    assert_eq!(
        result.refused_sheets,
        refused("Jan", RefusedSheetReason::NoAcceptedRow)
    );
    assert!(result.skipped_rows.is_empty());
    let writes = writes.lock().unwrap();
    assert!(writes.months_cleared.is_empty());
    assert_eq!(writes.procedures, 0);
}

// --- Error paths: infrastructure failures collapse to ImportFailed ---

#[tokio::test]
async fn execute_import_patient_lookup_db_error_returns_import_failed() {
    let mut patient_repo = MockPatientRepository::new();
    patient_repo
        .expect_read_all_patients()
        .returning(|| Err(anyhow::anyhow!("db down")));

    let mut parse_result = empty_parse_result();
    parse_result.patients = vec![ExcelPatient {
        temp_id: "tmp-1".to_string(),
        name: "Marie Dupont".to_string(),
        ssn: "1234567890123".to_string(),
        latest_fund: None,
    }];

    let orchestrator = make_orchestrator(OrchestratorMocks {
        patient_repo,
        ..Default::default()
    });
    let err = orchestrator
        .execute_import(parse_result, HashMap::new(), vec![], every_deletion())
        .await
        .unwrap_err();
    assert_eq!(err, ExcelImportError::ImportFailed);
}

#[tokio::test]
async fn execute_import_fund_lookup_db_error_returns_import_failed() {
    let mut fund_repo = MockFundRepository::new();
    fund_repo
        .expect_read_all_funds()
        .returning(|| Err(anyhow::anyhow!("db down")));

    let mut parse_result = empty_parse_result();
    parse_result.funds = vec![ExcelFund {
        temp_id: "fund-tmp-1".to_string(),
        fund_identifier: "CPAM".to_string(),
        fund_name: "CPAM France".to_string(),
        fund_address: None,
    }];

    let orchestrator = make_orchestrator(OrchestratorMocks {
        fund_repo,
        ..Default::default()
    });
    let err = orchestrator
        .execute_import(parse_result, HashMap::new(), vec![], every_deletion())
        .await
        .unwrap_err();
    assert_eq!(err, ExcelImportError::ImportFailed);
}

#[tokio::test]
async fn execute_import_patient_write_error_returns_import_failed() {
    let mut patient_repo = MockPatientRepository::new();
    patient_repo
        .expect_read_all_patients()
        .returning(|| Ok(vec![]));

    let mut parse_result = empty_parse_result();
    parse_result.patients = vec![ExcelPatient {
        temp_id: "tmp-1".to_string(),
        name: "Marie Dupont".to_string(),
        ssn: "1234567890123".to_string(),
        latest_fund: None,
    }];

    let orchestrator = make_orchestrator(OrchestratorMocks {
        patient_repo,
        writes_fail: true,
        ..Default::default()
    });
    let err = orchestrator
        .execute_import(parse_result, HashMap::new(), vec![], every_deletion())
        .await
        .unwrap_err();
    assert_eq!(err, ExcelImportError::ImportFailed);
}

#[tokio::test]
async fn execute_import_fund_write_error_returns_import_failed() {
    let mut fund_repo = MockFundRepository::new();
    fund_repo.expect_read_all_funds().returning(|| Ok(vec![]));

    let mut parse_result = empty_parse_result();
    parse_result.funds = vec![ExcelFund {
        temp_id: "fund-tmp-1".to_string(),
        fund_identifier: "CPAM".to_string(),
        fund_name: "CPAM France".to_string(),
        fund_address: None,
    }];

    let orchestrator = make_orchestrator(OrchestratorMocks {
        fund_repo,
        writes_fail: true,
        ..Default::default()
    });
    let err = orchestrator
        .execute_import(parse_result, HashMap::new(), vec![], every_deletion())
        .await
        .unwrap_err();
    assert_eq!(err, ExcelImportError::ImportFailed);
}

/// EXI-179: a workbook fund that fails validation fails the import.
#[tokio::test]
async fn exi_179_a_fund_that_fails_validation_fails_the_import() {
    let mut fund_repo = MockFundRepository::new();
    fund_repo.expect_read_all_funds().returning(|| Ok(vec![]));

    let mut parse_result = empty_parse_result();
    parse_result.funds = vec![ExcelFund {
        temp_id: "fund-tmp-1".to_string(),
        fund_identifier: String::new(),
        fund_name: String::new(),
        fund_address: None,
    }];

    let orchestrator = make_orchestrator(OrchestratorMocks {
        fund_repo,
        ..Default::default()
    });
    let err = orchestrator
        .execute_import(parse_result, HashMap::new(), vec![], every_deletion())
        .await
        .unwrap_err();
    assert_eq!(err, ExcelImportError::FundInvalid);
}

/// A well-formed procedure row anchors `workbook_year`, so the sheet-level
/// block check runs. The repo erroring there collapses to ImportFailed.
fn parse_result_with_january_anchor() -> ParseExcelResponse {
    let mut parse_result = empty_parse_result();
    parse_result.procedures = vec![ExcelProcedure {
        patient_name: "Claire Exemple".to_string(),
        patient_temp_id: "tmp-anchor".to_string(),
        fund_temp_id: None,
        procedure_type_tmp_id: "type-anchor".to_string(),
        amount: 0,
        procedure_date: "2026-01-15".to_string(),
        sheet_month: "Jan".to_string(),
        payment_method: None,
        confirmed_payment_date: None,
        paid_amount: None,
        awaited_amount: None,
        source_row: 2,
    }];
    parse_result
}

#[tokio::test]
async fn execute_import_has_blocking_db_error_returns_import_failed() {
    let mut proc_repo = MockProcedureRepository::new();
    proc_repo
        .expect_find_blocking_in_months()
        .returning(|_| Err(anyhow::anyhow!("db down")));

    let orchestrator = make_orchestrator(OrchestratorMocks {
        proc_repo,
        ..Default::default()
    });
    let err = orchestrator
        .execute_import(
            parse_result_with_january_anchor(),
            HashMap::new(),
            vec!["Jan".to_string()],
            every_deletion(),
        )
        .await
        .unwrap_err();
    assert_eq!(err, ExcelImportError::ImportFailed);
}

#[tokio::test]
async fn execute_import_write_error_returns_import_failed() {
    let mut fund_repo = MockFundRepository::new();
    fund_repo.expect_read_all_funds().returning(|| Ok(vec![]));
    let mut parse_result = empty_parse_result();
    parse_result.funds = vec![ExcelFund {
        temp_id: "fund-tmp-1".to_string(),
        fund_identifier: "59".to_string(),
        fund_name: "CPAM 59".to_string(),
        fund_address: None,
    }];

    let orchestrator = make_orchestrator(OrchestratorMocks {
        fund_repo,
        writes_fail: true,
        ..Default::default()
    });
    let err = orchestrator
        .execute_import(parse_result, HashMap::new(), vec![], every_deletion())
        .await
        .unwrap_err();
    assert_eq!(err, ExcelImportError::ImportFailed);
}

/// EXI-211 — A monthly sheet the parse skipped whole is refused as one with no accepted
/// row, in month order; a sheet that is no monthly one is not.
#[tokio::test]
async fn exi_211_a_sheet_skipped_whole_at_the_parse_is_refused() {
    let skipped = |sheet: &str, row_number: u32| SkippedRow {
        sheet: sheet.to_string(),
        row_number,
        patient_name: None,
        reason: SkipReason::MissingDate,
    };
    let mut parse_result = empty_parse_result();
    parse_result.parsing_issues.skipped_rows = vec![
        skipped("Patiente", 3),
        skipped("Fév", 4),
        skipped("Fév", 5),
        skipped("Jan", 4),
    ];

    let result = make_orchestrator(OrchestratorMocks::default())
        .execute_import(parse_result, HashMap::new(), vec![], every_deletion())
        .await
        .unwrap();

    assert_eq!(result.months_imported, 0);
    let expected: Vec<RefusedSheet> = ["Jan", "Fév"]
        .into_iter()
        .flat_map(|sheet| refused(sheet, RefusedSheetReason::NoAcceptedRow))
        .collect();
    assert_eq!(result.refused_sheets, expected);
    assert!(result.blocked_months.is_empty());
}
