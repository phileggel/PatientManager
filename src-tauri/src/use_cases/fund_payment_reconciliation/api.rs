use super::error::{
    FundPaymentReconciliationError, FundPaymentReconciliationTask, StatementCopyError,
};
use super::parsing::pdf_parser;
use super::service::{ensure_has_text, ReconciliationService};
use crate::shared::logger::BACKEND;
use crate::shared::pdf_extractor;
use crate::shared::secure_path::{self, PathPolicy};
use chrono::NaiveDate;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::State;

use super::dto::*;
use super::split::SplitPart;
use super::statement_copy::{StatementCopy, StatementCopyService};

// ============ Standalone functions (thin wrappers — testable without Tauri State) ============

pub async fn reconcile_and_create_candidates_fn(
    parse_result: PdfParseResult,
    service: Arc<ReconciliationService>,
) -> Result<ReconcileAndCandidatesResponse, FundPaymentReconciliationError> {
    service.reconcile(parse_result).await
}

pub async fn create_fund_payment_with_auto_corrections_fn(
    request: CreateFundPaymentWithAutoCorrectionsRequest,
    patient_service: Arc<crate::context::patient::PatientService>,
    orchestrator: Arc<super::FundPaymentReconciliationOrchestrator>,
) -> Result<Vec<crate::context::fund::FundPaymentGroup>, FundPaymentReconciliationError> {
    orchestrator
        .create_multiple_with_auto_corrections(
            request.candidates,
            request.auto_corrections,
            patient_service,
        )
        .await
}

pub async fn get_unreconciled_procedures_in_range_fn(
    start_date: String,
    end_date: String,
    service: Arc<ReconciliationService>,
) -> Result<Vec<UnreconciledProcedure>, FundPaymentReconciliationError> {
    let parse = |raw: &str, field: &str| {
        NaiveDate::parse_from_str(raw, "%Y-%m-%d").map_err(|e| {
            tracing::warn!(target: BACKEND, field, error = %e, "Invalid date in unreconciled range query");
            FundPaymentReconciliationError::from(FundPaymentReconciliationTask::InvalidDateRange)
        })
    };
    let start = parse(&start_date, "start_date")?;
    let end = parse(&end_date, "end_date")?;
    service.find_unreconciled_in_range(start, end).await
}

// ============ Handlers ============

/// Handler for PDF text extraction from file path
#[tauri::command]
pub async fn extract_pdf_text(file_path: String) -> Result<String, FundPaymentReconciliationError> {
    tracing::info!(target: BACKEND, "Extracting text from PDF");

    let canonical = validated_path(&file_path, secure_path::user_home(), PICKED_PDF)
        .map_err(|_| FundPaymentReconciliationTask::PdfPathRejected)?;
    let result = pdf_extractor::read_apart(&canonical, |pdf| pdf_extractor::extract_pdf_text(pdf)).await.map_err(|e| {
        tracing::error!(target: BACKEND, kind = %pdf_extractor::failure_kind(&e), "PDF text extraction failed");
        FundPaymentReconciliationError::from(FundPaymentReconciliationTask::PdfExtractionFailed)
    })?;
    let result = ensure_has_text(result)?;

    tracing::info!(
        target: BACKEND,
        "Successfully extracted {} characters from PDF",
        result.len()
    );

    Ok(result)
}

const PICKED_PDF: PathPolicy = PathPolicy::ExistingFile {
    extensions: &["pdf"],
};

const NEW_TEXT_FILE: PathPolicy = PathPolicy::NewFileInExistingDir {
    extensions: &["txt"],
};

/// Why a picked path is not used; the cause is in the log.
#[derive(Debug, PartialEq)]
enum PathRefusal {
    HomeUnresolved,
    Rejected,
}

/// The canonical path of a file the user picked under their home folder.
fn validated_path(
    path: &str,
    home: Option<PathBuf>,
    policy: PathPolicy,
) -> Result<PathBuf, PathRefusal> {
    let allowed_root = home.ok_or_else(|| {
        tracing::error!(target: BACKEND, "Cannot resolve user home directory");
        PathRefusal::HomeUnresolved
    })?;
    secure_path::validate_user_path(path, &allowed_root, policy).map_err(|e| {
        tracing::warn!(target: BACKEND, error = %e, "Path rejected by validator");
        PathRefusal::Rejected
    })
}

/// Makes the anonymised copy of a statement (ASC-010 to ASC-031) and gives it to be read
/// before it is saved.
#[tauri::command]
pub async fn prepare_statement_copy(
    file_path: String,
    service: State<'_, Arc<StatementCopyService>>,
) -> Result<StatementCopy, StatementCopyError> {
    let pdf_path =
        validated_path(&file_path, secure_path::user_home(), PICKED_PDF).map_err(|refusal| {
            match refusal {
                PathRefusal::HomeUnresolved => StatementCopyError::HomeUnresolved,
                PathRefusal::Rejected => StatementCopyError::PdfPathRejected,
            }
        })?;
    service.prepare(&pdf_path).await
}

/// ASC-032 — writes the copy prepared last to a new `.txt` file under the home folder.
#[tauri::command]
pub async fn save_statement_copy(
    dest_path: String,
    service: State<'_, Arc<StatementCopyService>>,
) -> Result<(), StatementCopyError> {
    let dest =
        validated_path(&dest_path, secure_path::user_home(), NEW_TEXT_FILE).map_err(|refusal| {
            match refusal {
                PathRefusal::HomeUnresolved => StatementCopyError::HomeUnresolved,
                PathRefusal::Rejected => StatementCopyError::PathRejected,
            }
        })?;
    service.save(&dest).await
}

/// ASC-014 — gives up the copy prepared last, or the one being prepared.
#[tauri::command]
pub fn discard_statement_copy(service: State<'_, Arc<StatementCopyService>>) {
    service.discard();
}

/// Handler for parsing extracted PDF text into structured procedure groups.
/// Normalization (French date parsing) happens here — lines with unparseable
/// dates are counted as unparsed rather than propagating errors.
#[tauri::command]
pub async fn parse_pdf_text(text: String) -> PdfParseResult {
    tracing::info!(target: BACKEND, chars = text.len(), "Parsing PDF text");

    let result = pdf_parser::parse_pdf_text(&text);

    tracing::info!(
        target: BACKEND,
        groups = result.groups.len(),
        total_lines = result.groups.iter().map(|g| g.lines.len()).sum::<usize>(),
        "PDF text parsed"
    );

    result
}

/// Checks a split of a PDF line into procedures before the card accepts it
/// (FPA-258): every refusal at once, the split's own and each part's.
#[tauri::command]
pub fn check_split_into_procedures(
    line: NormalizedPdfLine,
    parts: Vec<SplitPart>,
) -> Result<(), FundPaymentReconciliationError> {
    tracing::info!(target: BACKEND, part_count = parts.len(), "Checking a split of a PDF line");
    super::read_split(&line, &parts)?;
    Ok(())
}

/// Checks the distribution of a line over several procedures before the card validates it
/// (FPA-304): whether it is accepted, on the procedures as they are recorded now.
#[tauri::command]
pub async fn check_distribution(
    line_amount: i64,
    shares: Vec<DistributionShare>,
    orchestrator: State<'_, Arc<super::FundPaymentReconciliationOrchestrator>>,
) -> Result<bool, FundPaymentReconciliationError> {
    tracing::info!(target: BACKEND, share_count = shares.len(), "Checking a distribution of a PDF line");
    orchestrator
        .is_distribution_accepted(line_amount, shares)
        .await
}

/// Handler for complete reconciliation workflow: reconcile PDF and group into candidates
#[tauri::command]
pub async fn reconcile_and_create_candidates(
    parse_result: PdfParseResult,
    service: State<'_, Arc<ReconciliationService>>,
) -> Result<ReconcileAndCandidatesResponse, FundPaymentReconciliationError> {
    tracing::info!(target: BACKEND, "Starting complete reconciliation workflow");
    reconcile_and_create_candidates_fn(parse_result, service.inner().clone())
        .await
        .inspect(|resp| {
            let issue_count = resp.reconciliation.issue_count();
            tracing::info!(
                target: BACKEND,
                "Workflow complete: {} candidates, {} perfect matches, {} issues",
                resp.candidates.len(),
                resp.reconciliation.matches.len() - issue_count,
                issue_count
            );
        })
        .inspect_err(|e| {
            tracing::error!(target: BACKEND, error = %e, operation = "reconcile_and_create_candidates", "Reconciliation workflow failed");
        })
}

/// Handler for creating fund payment groups with auto-corrections for anomalies
#[tauri::command]
pub async fn create_fund_payment_with_auto_corrections(
    request: CreateFundPaymentWithAutoCorrectionsRequest,
    patient_service: tauri::State<'_, std::sync::Arc<crate::context::patient::PatientService>>,
    orchestrator: tauri::State<'_, std::sync::Arc<super::FundPaymentReconciliationOrchestrator>>,
) -> Result<Vec<crate::context::fund::FundPaymentGroup>, FundPaymentReconciliationError> {
    create_fund_payment_with_auto_corrections_fn(
        request,
        patient_service.inner().clone(),
        orchestrator.inner().clone(),
    )
    .await
    .inspect_err(|e| {
        tracing::error!(target: BACKEND, error = %e, operation = "create_fund_payment_with_auto_corrections", "Fund payment creation with corrections failed");
    })
}

/// Handler for getting all unreconciled procedures in a date range (for post-reconciliation report)
#[tauri::command]
pub async fn get_unreconciled_procedures_in_range(
    start_date: String,
    end_date: String,
    service: State<'_, Arc<ReconciliationService>>,
) -> Result<Vec<UnreconciledProcedure>, FundPaymentReconciliationError> {
    tracing::info!(
        target: BACKEND,
        "Getting unreconciled procedures from {} to {}",
        start_date,
        end_date
    );
    get_unreconciled_procedures_in_range_fn(start_date, end_date, service.inner().clone())
        .await
        .inspect_err(|e| {
            tracing::error!(target: BACKEND, error = %e, operation = "get_unreconciled_procedures_in_range", "Unreconciled query failed");
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pdf_line(label: &str) -> NormalizedPdfLine {
        let date = NaiveDate::from_ymd_opt(2026, 1, 15).unwrap();
        NormalizedPdfLine {
            line_index: 0,
            payment_date: date,
            invoice_number: format!("{label}-inv"),
            fund_name: label.to_string(),
            patient_name: format!("{label}-patient"),
            ssn: "1234567890123".to_string(),
            nature: "SF".to_string(),
            procedure_start_date: date,
            procedure_end_date: date,
            is_period: false,
            amount: 100,
        }
    }

    fn db_match(id: &str) -> DbMatch {
        DbMatch {
            procedure_id: id.to_string(),
            procedure_date: NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
            fund_id: None,
            amount: Some(100),
            anomalies: vec![],
        }
    }

    #[test]
    fn asc_032_a_copy_is_saved_as_a_text_file_under_the_home_folder() {
        let home = tempfile::tempdir().unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        let picked = |folder: &tempfile::TempDir, name: &str| {
            let path = folder.path().join(name);
            validated_path(
                path.to_str().unwrap(),
                Some(home.path().to_path_buf()),
                NEW_TEXT_FILE,
            )
        };
        let accepted = picked(&home, "copy.txt");
        assert!(accepted.is_ok());
        for refused in [picked(&home, "copy.pdf"), picked(&elsewhere, "copy.txt")] {
            assert_eq!(refused, Err(PathRefusal::Rejected));
        }
        let homeless = validated_path("copy.txt", None, NEW_TEXT_FILE);
        assert_eq!(homeless, Err(PathRefusal::HomeUnresolved));
    }

    #[test]
    fn is_issue_returns_true_only_for_issue_variants() {
        let perfect_single = ReconciliationMatch::PerfectSingleMatch {
            pdf_line: pdf_line("ok"),
            db_match: db_match("p1"),
        };
        let perfect_group = ReconciliationMatch::PerfectGroupMatch {
            pdf_line: pdf_line("ok"),
            db_matches: vec![db_match("p1")],
        };
        let single_issue = ReconciliationMatch::SingleMatchIssue {
            pdf_line: pdf_line("bad"),
            db_match: db_match("p1"),
        };
        let group_issue = ReconciliationMatch::GroupMatchIssue {
            pdf_line: pdf_line("bad"),
            db_matches: vec![db_match("p1")],
        };
        let too_many = ReconciliationMatch::TooManyMatchIssue {
            pdf_line: pdf_line("many"),
            candidate_ids: vec!["a".into(), "b".into()],
        };
        let not_found = ReconciliationMatch::NotFoundIssue {
            pdf_line: pdf_line("missing"),
            nearby_candidates: vec![],
            refund_sources: Default::default(),
            ssn_holder: None,
        };

        assert!(!perfect_single.is_issue());
        assert!(!perfect_group.is_issue());
        assert!(single_issue.is_issue());
        assert!(group_issue.is_issue());
        assert!(too_many.is_issue());
        assert!(not_found.is_issue());
    }

    #[test]
    fn issue_count_counts_only_issue_variants() {
        let result = ReconciliationResult {
            matches: vec![
                ReconciliationMatch::PerfectSingleMatch {
                    pdf_line: pdf_line("ok"),
                    db_match: db_match("p1"),
                },
                ReconciliationMatch::SingleMatchIssue {
                    pdf_line: pdf_line("bad"),
                    db_match: db_match("p2"),
                },
                ReconciliationMatch::NotFoundIssue {
                    pdf_line: pdf_line("missing"),
                    nearby_candidates: vec![],
                    refund_sources: Default::default(),
                    ssn_holder: None,
                },
            ],
        };
        assert_eq!(result.issue_count(), 2);
        assert_eq!(
            result.matches.len() - result.issue_count(),
            1,
            "perfect-match count derived correctly"
        );
    }

    #[test]
    fn issue_count_is_zero_for_empty_result() {
        let result = ReconciliationResult { matches: vec![] };
        assert_eq!(result.issue_count(), 0);
    }

    /// A malformed wire date short-circuits to `Task::InvalidDateRange` before
    /// the service (and thus the repository) is ever touched — the mock repos
    /// carry zero expectations, so any DB call would panic the test.
    #[tokio::test]
    async fn get_unreconciled_in_range_invalid_date_returns_typed_error() {
        use crate::context::fund::{MockFundPaymentRepository, MockFundRepository};
        use crate::context::patient::MockPatientRepository;
        use crate::context::procedure::{MockProcedureRefundRepository, MockProcedureRepository};

        let service = Arc::new(ReconciliationService::new(
            Arc::new(MockProcedureRepository::new()),
            Arc::new(MockFundRepository::new()),
            Arc::new(MockFundPaymentRepository::new()),
            Arc::new(MockPatientRepository::new()),
            Arc::new(MockProcedureRefundRepository::new()),
        ));

        let result = get_unreconciled_procedures_in_range_fn(
            "not-a-date".to_string(),
            "2026-01-31".to_string(),
            service,
        )
        .await;

        assert!(
            matches!(
                result,
                Err(FundPaymentReconciliationError::Task(
                    FundPaymentReconciliationTask::InvalidDateRange
                ))
            ),
            "invalid start_date must return InvalidDateRange, got: {result:?}",
        );
    }

    /// Boundary path-validation: a path that is non-existent / outside the
    /// allowed root (or an unresolvable home) is rejected with the typed
    /// `PdfPathRejected` — the new `extract_pdf_text` command error branch.
    #[tokio::test]
    async fn extract_pdf_text_rejects_invalid_path() {
        let result = extract_pdf_text("/no/such/file/at/all.pdf".to_string()).await;

        assert!(
            matches!(
                result,
                Err(FundPaymentReconciliationError::Task(
                    FundPaymentReconciliationTask::PdfPathRejected
                ))
            ),
            "invalid path must return PdfPathRejected, got: {result:?}",
        );
    }

    #[tokio::test]
    async fn test_1165_a_pdf_the_library_panics_on_is_answered_as_unreadable() {
        let home = secure_path::user_home().expect("home directory");
        let dir = tempfile::tempdir_in(home).expect("tempdir in home");
        let path = dir.path().join("statement.pdf");
        std::fs::write(&path, pdf_extractor::pdf_the_library_panics_on()).expect("write file");

        let result = extract_pdf_text(path.to_string_lossy().into_owned()).await;

        assert!(
            matches!(
                result,
                Err(FundPaymentReconciliationError::Task(
                    FundPaymentReconciliationTask::PdfExtractionFailed
                ))
            ),
            "{result:?}",
        );
    }
}
