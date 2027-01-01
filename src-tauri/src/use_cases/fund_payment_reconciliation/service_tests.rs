use super::*;
use crate::context::fund::{Fund, FundPaymentLine, MockFundPaymentRepository, MockFundRepository};
use crate::context::patient::{test_helpers::make_patient_with_id, MockPatientRepository};
use crate::context::procedure::{
    ExpectedPaymentMethod, MockProcedureRefundRepository, MockProcedureRepository,
    UnreconciledProcedure as DomainUnreconciled,
};
use crate::use_cases::fund_payment_reconciliation::dto::{
    AnomalyType, NormalizedPdfLine, PdfParseResult, PdfProcedureGroup, ReconciliationMatch,
};
use chrono::NaiveDate;

fn make_service(
    proc_repo: MockProcedureRepository,
    fund_repo: MockFundRepository,
) -> ReconciliationService {
    let mut patients = MockPatientRepository::new();
    patients
        .expect_find_patients_by_ssns()
        .returning(|_| Ok(vec![]));
    make_service_on(proc_repo, fund_repo, patients)
}

fn make_service_on(
    proc_repo: MockProcedureRepository,
    fund_repo: MockFundRepository,
    patients: MockPatientRepository,
) -> ReconciliationService {
    ReconciliationService::new(
        Arc::new(proc_repo),
        Arc::new(fund_repo),
        Arc::new(MockFundPaymentRepository::new()),
        Arc::new(patients),
        Arc::new(MockProcedureRefundRepository::new()),
    )
}

fn pdf_group(label: &str, total_amount: i64) -> PdfProcedureGroup {
    PdfProcedureGroup {
        fund_label: label.to_string(),
        fund_full_name: label.to_string(),
        payment_date: NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
        total_amount,
        is_read: true,
        is_total_valid: true,
        lines_total: total_amount,
        lines: vec![],
    }
}

#[test]
fn test_fpa_070_groups_without_a_positive_total_leave_the_import() {
    let parse_result = PdfParseResult {
        groups: vec![
            pdf_group("paid", 100),
            pdf_group("taken-back", -26_500),
            pdf_group("nil", 0),
            pdf_group("paid-too", 1),
        ],
        unparsed_line_count: 2,
        unparsed_lines: vec!["x".to_string()],
        unclosed_dates: None,
    };

    let (kept, left_out) = split_out_groups_without_positive_total(parse_result);

    let labels = |groups: &[PdfProcedureGroup]| -> Vec<String> {
        groups.iter().map(|g| g.fund_label.clone()).collect()
    };
    assert_eq!(labels(&kept.groups), ["paid", "paid-too"]);
    assert_eq!(
        (kept.unparsed_line_count, kept.unparsed_lines.len()),
        (2, 1)
    );
    assert_eq!(
        left_out
            .iter()
            .map(|g| (g.fund_label.as_str(), g.total_amount))
            .collect::<Vec<_>>(),
        [("taken-back", -26_500), ("nil", 0)]
    );
}

#[tokio::test]
async fn test_fpa_065_a_pdf_with_no_line_is_refused_before_the_pass() {
    // No repository expectation: a read during the pass would fail the test.
    let service = make_service(MockProcedureRepository::new(), MockFundRepository::new());
    for groups in [vec![], vec![pdf_group("paid", 100)]] {
        let err = service
            .reconcile(PdfParseResult {
                groups,
                unparsed_line_count: 3,
                unparsed_lines: vec![],
                unclosed_dates: None,
            })
            .await
            .expect_err("nothing to review");
        assert_eq!(
            serde_json::to_value(&err).expect("serialize"),
            serde_json::json!({ "code": "PdfHasNoLine" }),
        );
    }
}

#[test]
fn test_fpa_060_a_pdf_with_no_text_is_refused() {
    for text in ["", "\u{c}\u{c}\u{c}", " \n\t "] {
        let err = ensure_has_text(text.to_string()).expect_err("no text must be refused");
        assert_eq!(
            serde_json::to_value(&err).expect("serialize"),
            serde_json::json!({ "code": "PdfHasNoText" }),
            "{text:?}"
        );
    }
}

#[test]
fn test_fpa_060_a_pdf_with_text_goes_on_unchanged() {
    assert_eq!(
        ensure_has_text(" CPAM 12,00 ".to_string()).expect("text is kept"),
        " CPAM 12,00 "
    );
}

#[tokio::test]
async fn fpr_033_fpa_500a_a_written_off_procedure_is_neither_listed_nor_in_the_total() {
    let mut proc_repo = MockProcedureRepository::new();
    proc_repo
        .expect_find_unreconciled_by_date_range()
        .returning(|_, _| {
            let row = |id: &str, written_off| DomainUnreconciled {
                procedure_id: id.to_string(),
                patient_name: Some("Marie Dupont".to_string()),
                patient_ssn: Some("1234567890123".to_string()),
                procedure_date: NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
                fund_id: None,
                amount: Some(10000),
                written_off,
                expected_payment_method: ExpectedPaymentMethod::Fund,
            };
            Ok(vec![
                row("proc-1", false),
                row("written-off", true),
                row("proc-3", false),
            ])
        });
    let fund_repo = MockFundRepository::new();

    let service = make_service(proc_repo, fund_repo);
    let result = service
        .find_unreconciled_in_range(
            NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            NaiveDate::from_ymd_opt(2026, 1, 31).unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(result.procedures.len(), 2);
    // FPR-033 — the total is of the procedures listed.
    assert_eq!(result.total_amount, 20000);
    assert_eq!(result.procedures[0].procedure_id, "proc-1");
    assert_eq!(result.procedures[0].patient_name, "Marie Dupont");
    assert_eq!(result.procedures[0].ssn, "1234567890123");
    assert_eq!(result.procedures[0].amount, 10000);
}

#[tokio::test]
async fn find_unreconciled_in_range_uses_defaults_for_none_fields() {
    let mut proc_repo = MockProcedureRepository::new();
    proc_repo
        .expect_find_unreconciled_by_date_range()
        .returning(|_, _| {
            Ok(vec![DomainUnreconciled {
                procedure_id: "proc-2".to_string(),
                patient_name: None,
                patient_ssn: None,
                procedure_date: NaiveDate::from_ymd_opt(2026, 2, 1).unwrap(),
                fund_id: None,
                amount: None,
                written_off: false,
                expected_payment_method: ExpectedPaymentMethod::Fund,
            }])
        });
    let fund_repo = MockFundRepository::new();

    let service = make_service(proc_repo, fund_repo);
    let result = service
        .find_unreconciled_in_range(
            NaiveDate::from_ymd_opt(2026, 2, 1).unwrap(),
            NaiveDate::from_ymd_opt(2026, 2, 28).unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(result.procedures.len(), 1);
    assert_eq!(result.procedures[0].patient_name, "");
    assert_eq!(result.procedures[0].ssn, "");
    assert_eq!(result.procedures[0].amount, 0);
}

#[tokio::test]
async fn find_unreconciled_in_range_propagates_error() {
    let mut proc_repo = MockProcedureRepository::new();
    proc_repo
        .expect_find_unreconciled_by_date_range()
        .returning(|_, _| Err(anyhow::anyhow!("DB error")));
    let fund_repo = MockFundRepository::new();

    let service = make_service(proc_repo, fund_repo);
    let result = service
        .find_unreconciled_in_range(
            NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            NaiveDate::from_ymd_opt(2026, 1, 31).unwrap(),
        )
        .await;

    assert!(
        matches!(
            result,
            Err(FundPaymentReconciliationError::Task(
                FundPaymentReconciliationTask::DatabaseError
            ))
        ),
        "repository failure must surface as Task::DatabaseError, got: {result:?}",
    );
}

#[tokio::test]
async fn test_fpa_072_a_pdf_with_only_left_out_groups_is_answered_not_refused() {
    let mut proc_repo = MockProcedureRepository::new();
    proc_repo
        .expect_find_unreconciled_by_date_range()
        .returning(|_, _| Ok(vec![]));
    let mut fund_repo = MockFundRepository::new();
    fund_repo.expect_read_all_funds().returning(|| Ok(vec![]));

    let service = make_service(proc_repo, fund_repo);
    // Group exists but has no lines — still empty all_lines
    let result = service
        .reconcile(PdfParseResult {
            groups: vec![PdfProcedureGroup {
                fund_label: "CPAM 75".to_string(),
                fund_full_name: "CPAM Paris".to_string(),
                payment_date: chrono::NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
                total_amount: 0,
                is_read: true,
                is_total_valid: true,
                lines_total: 0,
                lines: vec![],
            }],
            unparsed_line_count: 0,
            unparsed_lines: vec![],
            unclosed_dates: None,
        })
        .await
        .unwrap();

    assert!(result.reconciliation.matches.is_empty());
    assert_eq!(result.left_out_groups.len(), 1);
}

fn make_pdf_line(ssn: &str, amount: i64, date_str: &str) -> NormalizedPdfLine {
    let date = chrono::NaiveDate::parse_from_str(date_str, "%Y-%m-%d").unwrap();
    NormalizedPdfLine {
        line_index: 0,
        payment_date: date + chrono::Duration::days(5),
        invoice_number: "INV001".into(),
        fund_name: "CPAM 75".into(),
        patient_name: "Test Patient".into(),
        ssn: ssn.into(),
        nature: "SF".into(),
        procedure_start_date: date,
        procedure_end_date: date,
        is_period: false,
        amount,
    }
}

fn make_group(ssn: &str, amount: i64, date_str: &str) -> PdfProcedureGroup {
    let date = chrono::NaiveDate::parse_from_str(date_str, "%Y-%m-%d").unwrap();
    PdfProcedureGroup {
        fund_label: "CPAM 75".into(),
        fund_full_name: "CPAM Paris".into(),
        payment_date: date + chrono::Duration::days(5),
        total_amount: amount,
        is_read: true,
        is_total_valid: true,
        lines_total: amount,
        lines: vec![make_pdf_line(ssn, amount, date_str)],
    }
}

fn make_procedure_with_status_and_amount(
    amount: i64,
    date_str: &str,
    status: crate::context::procedure::ProcedureStatus,
) -> crate::context::procedure::Procedure {
    crate::context::procedure::Procedure::new(
        "patient-1".into(),
        None,
        "type-1".into(),
        NaiveDate::parse_from_str(date_str, "%Y-%m-%d").unwrap(),
        amount,
        crate::context::procedure::PaymentMethod::None,
        None,
        None,
        None,
        status,
    )
    .unwrap()
}

#[tokio::test]
async fn reconcile_line_not_in_pool_produces_not_found() {
    let mut proc_repo = MockProcedureRepository::new();
    proc_repo
        .expect_find_procedures_by_ssns_and_date_range_with_ssn()
        .returning(|_, _, _| Ok(vec![]));
    proc_repo
        .expect_find_unreconciled_by_date_range()
        .returning(|_, _| Ok(vec![]));
    let mut fund_repo = MockFundRepository::new();
    fund_repo.expect_read_all_funds().returning(|| Ok(vec![]));

    let service = make_service(proc_repo, fund_repo);
    let result = service
        .reconcile(PdfParseResult {
            groups: vec![make_group("123456789012", 50000, "2026-01-15")],
            unparsed_line_count: 0,
            unparsed_lines: vec![],
            unclosed_dates: None,
        })
        .await
        .unwrap();

    assert_eq!(result.reconciliation.matches.len(), 1);
    assert!(matches!(
        result.reconciliation.matches[0],
        ReconciliationMatch::NotFoundIssue { .. }
    ));
    assert_eq!(result.candidates.len(), 1);
    assert!(!result.candidates[0].is_fully_covered);
}

/// Issue #61 reproduction: a single fund-payment group with TWO lines
/// (23.50 + 3.50), same date / SSN / name, neither matching any DB
/// procedure. Expected: TWO `NotFoundIssue` matches — one per line — so the
/// correction UI proposes two `CreateProcedure` autocorrections. The bug
/// report says only one line (23.50) was ever proposed.
#[tokio::test]
async fn reconcile_two_unmatched_lines_same_group_produces_two_not_found() {
    let mut proc_repo = MockProcedureRepository::new();
    proc_repo
        .expect_find_procedures_by_ssns_and_date_range_with_ssn()
        .returning(|_, _, _| Ok(vec![]));
    proc_repo
        .expect_find_unreconciled_by_date_range()
        .returning(|_, _| Ok(vec![]));
    let mut fund_repo = MockFundRepository::new();
    fund_repo.expect_read_all_funds().returning(|| Ok(vec![]));

    // One group, two lines, same SSN/name/date, amounts 23.50 and 3.50.
    let date = chrono::NaiveDate::parse_from_str("2026-04-29", "%Y-%m-%d").unwrap();
    let mut line_a = make_pdf_line("123456789012", 23500, "2026-04-29");
    line_a.line_index = 0;
    let mut line_b = make_pdf_line("123456789012", 3500, "2026-04-29");
    line_b.line_index = 1;
    let group = PdfProcedureGroup {
        fund_label: "CPAM 75".into(),
        fund_full_name: "CPAM Paris".into(),
        payment_date: date + chrono::Duration::days(5),
        total_amount: 27000,
        is_read: true,
        is_total_valid: true,
        lines_total: 27000,
        lines: vec![line_a, line_b],
    };

    let service = make_service(proc_repo, fund_repo);
    let result = service
        .reconcile(PdfParseResult {
            groups: vec![group],
            unparsed_line_count: 0,
            unparsed_lines: vec![],
            unclosed_dates: None,
        })
        .await
        .unwrap();

    let not_found: Vec<_> = result
        .reconciliation
        .matches
        .iter()
        .filter(|m| matches!(m, ReconciliationMatch::NotFoundIssue { .. }))
        .collect();

    // Expectation per issue #61: two unmatched lines → two proposals.
    assert_eq!(
        not_found.len(),
        2,
        "expected two NotFoundIssue (one per line: 23.50 and 3.50), got {}",
        not_found.len()
    );
}

/// FPA-161: a line not found is offered the unreconciled procedures dated within one day of it,
/// minus those already matched in this pass.
#[tokio::test]
async fn fpa_161_nearby_candidates_window_and_matched_exclusion() {
    use crate::context::procedure::ProcedureStatus;

    let matched =
        make_procedure_with_status_and_amount(50000, "2026-01-15", ProcedureStatus::Created);
    let matched_id = matched.id.clone();
    let row = |id: &str, written_off| DomainUnreconciled {
        procedure_id: id.to_string(),
        patient_name: None,
        patient_ssn: None,
        procedure_date: NaiveDate::from_ymd_opt(2026, 1, 16).unwrap(),
        fund_id: None,
        amount: Some(30000),
        written_off,
        expected_payment_method: ExpectedPaymentMethod::Fund,
    };

    let mut proc_repo = MockProcedureRepository::new();
    proc_repo
        .expect_find_procedures_by_ssns_and_date_range_with_ssn()
        .returning(move |_, _, _| Ok(vec![("123456789012".into(), matched.clone())]));
    proc_repo
        .expect_find_unreconciled_by_date_range()
        .withf(|start, end| {
            *start == NaiveDate::from_ymd_opt(2026, 1, 14).unwrap()
                && *end == NaiveDate::from_ymd_opt(2026, 1, 16).unwrap()
        })
        .times(1)
        // PRO-342A — a written-off procedure stays a candidate.
        .returning(move |_, _| Ok(vec![row(&matched_id, false), row("nearby", true)]));
    let mut fund_repo = MockFundRepository::new();
    fund_repo.expect_read_all_funds().returning(|| Ok(vec![]));

    let mut group = make_group("123456789012", 80000, "2026-01-15");
    let mut missing = make_pdf_line("999999999999", 30000, "2026-01-15");
    missing.line_index = 1;
    group.lines.push(missing);

    let service = make_service(proc_repo, fund_repo);
    let result = service
        .reconcile(PdfParseResult {
            groups: vec![group],
            unparsed_line_count: 0,
            unparsed_lines: vec![],
            unclosed_dates: None,
        })
        .await
        .unwrap();

    let nearby: Vec<_> = result
        .reconciliation
        .matches
        .iter()
        .filter_map(|m| match m {
            ReconciliationMatch::NotFoundIssue {
                nearby_candidates, ..
            } => Some(nearby_candidates),
            _ => None,
        })
        .flatten()
        .map(|c| c.procedure_id.as_str())
        .collect();
    assert_eq!(nearby, ["nearby"]);
}

#[tokio::test]
async fn reconcile_perfect_single_match_detected() {
    use crate::context::procedure::ProcedureStatus;

    let proc = make_procedure_with_status_and_amount(50000, "2026-01-15", ProcedureStatus::Created);
    let proc_clone = proc.clone();

    let mut proc_repo = MockProcedureRepository::new();
    proc_repo
        .expect_find_procedures_by_ssns_and_date_range_with_ssn()
        .returning(move |_, _, _| Ok(vec![("123456789012".into(), proc_clone.clone())]));
    proc_repo
        .expect_find_unreconciled_by_date_range()
        .returning(|_, _| Ok(vec![]));
    let mut fund_repo = MockFundRepository::new();
    fund_repo.expect_read_all_funds().returning(|| Ok(vec![]));

    let service = make_service(proc_repo, fund_repo);
    let result = service
        .reconcile(PdfParseResult {
            groups: vec![make_group("123456789012", 50000, "2026-01-15")],
            unparsed_line_count: 0,
            unparsed_lines: vec![],
            unclosed_dates: None,
        })
        .await
        .unwrap();

    assert_eq!(result.reconciliation.matches.len(), 1);
    assert!(matches!(
        result.reconciliation.matches[0],
        ReconciliationMatch::PerfectSingleMatch { .. }
    ));
    assert_eq!(result.candidates.len(), 1);
    assert!(result.candidates[0].is_fully_covered);
}

#[tokio::test]
async fn reconcile_single_match_with_amount_issue_detected() {
    use crate::context::procedure::ProcedureStatus;

    // Procedure amount 40000, PDF 50000 → closest match but not perfect
    let proc = make_procedure_with_status_and_amount(40000, "2026-01-15", ProcedureStatus::Created);
    let proc_clone = proc.clone();

    let mut proc_repo = MockProcedureRepository::new();
    proc_repo
        .expect_find_procedures_by_ssns_and_date_range_with_ssn()
        .returning(move |_, _, _| Ok(vec![("123456789012".into(), proc_clone.clone())]));
    proc_repo
        .expect_find_unreconciled_by_date_range()
        .returning(|_, _| Ok(vec![]));
    let mut fund_repo = MockFundRepository::new();
    fund_repo.expect_read_all_funds().returning(|| Ok(vec![]));

    let service = make_service(proc_repo, fund_repo);
    let result = service
        .reconcile(PdfParseResult {
            groups: vec![make_group("123456789012", 50000, "2026-01-15")],
            unparsed_line_count: 0,
            unparsed_lines: vec![],
            unclosed_dates: None,
        })
        .await
        .unwrap();

    assert_eq!(result.reconciliation.matches.len(), 1);
    match &result.reconciliation.matches[0] {
        ReconciliationMatch::SingleMatchIssue { db_match, .. } => {
            assert_eq!(db_match.anomalies, [AnomalyType::AmountMismatch]);
        }
        other => panic!("the closest amount is taken, not {other:?}"),
    }
}

/// A line with the SSN of `make_patient_with_id`, which finds no procedure, read beside
/// these ones, each of a patient with this SSN.
async fn read_a_line_beside(
    nearby_ssns: &'static [&'static str],
    patients: MockPatientRepository,
) -> Result<ReconcileAndCandidatesResponse, FundPaymentReconciliationError> {
    let mut procedures = MockProcedureRepository::new();
    procedures
        .expect_find_procedures_by_ssns_and_date_range_with_ssn()
        .returning(|_, _, _| Ok(vec![]));
    procedures
        .expect_find_unreconciled_by_date_range()
        .returning(|_, _| {
            Ok((nearby_ssns.iter())
                .map(|ssn| DomainUnreconciled {
                    procedure_id: format!("of {ssn}"),
                    patient_name: None,
                    patient_ssn: Some(ssn.to_string()),
                    procedure_date: NaiveDate::from_ymd_opt(2026, 1, 16).unwrap(),
                    fund_id: None,
                    amount: Some(30_000),
                    written_off: false,
                    expected_payment_method: ExpectedPaymentMethod::Fund,
                })
                .collect())
        });
    let mut funds = MockFundRepository::new();
    funds.expect_read_all_funds().returning(|| Ok(vec![]));
    make_service_on(procedures, funds, patients)
        .reconcile(PdfParseResult {
            groups: vec![make_group("1234567890123", 80_000, "2026-01-15")],
            unparsed_line_count: 0,
            unparsed_lines: vec![],
            unclosed_dates: None,
        })
        .await
}

/// FPA-247 — a patient whose own record holds the line's SSN is never another one, though
/// a second record holds it too.
#[tokio::test]
async fn fpa_247_only_a_patient_with_another_ssn_is_another_patient() {
    let mut patients = MockPatientRepository::new();
    patients.expect_find_patients_by_ssns().returning(|_| {
        Ok(vec![
            make_patient_with_id("claire"),
            make_patient_with_id("julie"),
        ])
    });

    let read = read_a_line_beside(&["1234567890123", "2222222222222"], patients)
        .await
        .expect("the statement is read");

    let ReconciliationMatch::NotFoundIssue {
        nearby_candidates, ..
    } = &read.reconciliation.matches[0]
    else {
        panic!("the line finds no procedure");
    };
    let others: Vec<bool> = nearby_candidates
        .iter()
        .map(|candidate| candidate.is_other_patients)
        .collect();
    assert_eq!(others, [false, true]);
}

/// Who holds the SSN cannot be read: an error, never a line said to be nobody's.
#[tokio::test]
async fn fpa_247_a_holder_that_cannot_be_read_is_an_error() {
    let mut patients = MockPatientRepository::new();
    patients
        .expect_find_patients_by_ssns()
        .returning(|_| Err(anyhow::anyhow!("the disk is gone")));

    let result = read_a_line_beside(&[], patients).await;

    assert!(matches!(
        result,
        Err(FundPaymentReconciliationError::Task(
            FundPaymentReconciliationTask::DatabaseError
        ))
    ));
}

/// Reads two equal groups of a statement, one recorded payment equal to both, whose lines
/// are answered as given. Returns the lines left to handle.
async fn left_beside_a_recorded_payment(
    lines: fn() -> anyhow::Result<Vec<FundPaymentLine>>,
) -> Result<Vec<String>, FundPaymentReconciliationError> {
    let mut funds = MockFundRepository::new();
    funds.expect_read_all_funds().returning(|| {
        Ok(vec![Fund::restore(
            "fund-1".to_string(),
            "CPAM 75".to_string(),
            "CPAM 75".to_string(),
        )])
    });
    let mut payments = MockFundPaymentRepository::new();
    payments
        .expect_find_equal_group_ids()
        .returning(|_, _, _| Ok(vec!["recorded".to_string()]));
    payments
        .expect_read_lines_of_groups()
        .returning(move |_| lines());
    let mut procedures = MockProcedureRepository::new();
    procedures
        .expect_read_procedures_by_ids()
        .returning(|_| Ok(vec![]));
    procedures
        .expect_find_procedures_by_ssns_and_date_range_with_ssn()
        .returning(|_, _, _| Ok(vec![]));
    procedures
        .expect_find_unreconciled_by_date_range()
        .returning(|_, _| Ok(vec![]));
    let mut patients = MockPatientRepository::new();
    patients
        .expect_read_patients_by_ids()
        .returning(|_| Ok(vec![]));
    patients
        .expect_find_patients_by_ssns()
        .returning(|_| Ok(vec![]));
    let service = ReconciliationService::new(
        Arc::new(procedures),
        Arc::new(funds),
        Arc::new(payments),
        Arc::new(patients),
        Arc::new(MockProcedureRefundRepository::new()),
    );
    let mut second = make_group("2222222222222", 60_000, "2026-01-10");
    second.lines[0].line_index = 1;
    let parsed = PdfParseResult {
        groups: vec![make_group("1111111111111", 60_000, "2026-01-10"), second],
        unparsed_line_count: 0,
        unparsed_lines: vec![],
        unclosed_dates: None,
    };

    let read = service.reconcile(parsed).await?;
    Ok(read
        .candidates
        .iter()
        .flat_map(|candidate| &candidate.lines)
        .map(|line| format!("line {}", line.line_index))
        .collect())
}

/// FPA-061 — A recorded payment with no patient to know it by stands for the first group.
#[tokio::test]
async fn fpa_061_a_recorded_payment_of_nobody_stands_for_the_first_group() {
    let left = left_beside_a_recorded_payment(|| Ok(vec![]))
        .await
        .expect("read");

    assert_eq!(left, ["line 1"]);
}

/// Whom a recorded payment paid for cannot be read: an error, never a guess.
#[tokio::test]
async fn fpa_061_a_recorded_payment_that_cannot_be_read_is_an_error() {
    let left = left_beside_a_recorded_payment(|| Err(anyhow::anyhow!("the disk is gone"))).await;

    assert!(matches!(
        left,
        Err(FundPaymentReconciliationError::Task(
            FundPaymentReconciliationTask::DatabaseError
        ))
    ));
}
