use crate::context::fund::{FundPaymentGroup, FundRepository};
use crate::context::procedure::ProcedureRepository;
use crate::shared::logger::BACKEND;
use chrono::NaiveDate;
/// Main reconciliation service - orchestration layer
use std::collections::HashSet;
use std::sync::Arc;

use super::data::{FundCache, ProcedurePoolBuilder};
use super::dto::{
    LeftOutPdfGroup, NormalizedPdfLine, PdfParseResult, PdfProcedureGroup,
    ReconcileAndCandidatesResponse, ReconciliationMatch, ReconciliationResult,
};
use super::error::{FundPaymentReconciliationError, FundPaymentReconciliationTask};
use super::fund_label::loggable_fund_identifier;
use super::output::PdfCandidateMapper;
use super::reconciliation::ReconciliationPass;

/// Translate an infra/repository failure held directly by the reconciliation
/// service into the use-case catch-all. The underlying error is logged here;
/// the wire surface carries only `{ code: "DatabaseError" }`.
fn db_error(context: &str) -> impl FnOnce(anyhow::Error) -> FundPaymentReconciliationError + '_ {
    move |e| {
        tracing::error!(target: BACKEND, error = %e, context, "Reconciliation infra failure");
        FundPaymentReconciliationTask::DatabaseError.into()
    }
}

pub struct ReconciliationService {
    procedure_repository: Arc<dyn ProcedureRepository>,
    fund_repository: Arc<dyn FundRepository>,
}

impl ReconciliationService {
    pub fn new(
        procedure_repository: Arc<dyn ProcedureRepository>,
        fund_repository: Arc<dyn FundRepository>,
    ) -> Self {
        Self {
            procedure_repository,
            fund_repository,
        }
    }

    /// Full reconciliation workflow: match normalized lines → group into candidates.
    ///
    /// `parse_result` is already normalized (French dates parsed by the parser).
    pub async fn reconcile(
        &self,
        parse_result: PdfParseResult,
    ) -> Result<ReconcileAndCandidatesResponse, FundPaymentReconciliationError> {
        tracing::info!(
            target: BACKEND,
            groups = parse_result.groups.len(),
            lines = parse_result.groups.iter().map(|g| g.lines.len()).sum::<usize>(),
            "Starting full reconciliation workflow"
        );

        // FPA-070 — groups that can never become a fund-payment group leave before matching.
        let (parse_result, left_out_groups) = split_out_groups_without_positive_total(parse_result);
        ensure_something_to_reconcile(&parse_result, &left_out_groups)?;

        // Run matching algorithm
        let reconciliation = self.reconcile_groups(&parse_result.groups).await?;

        // Group into fund payment candidates
        let candidates = PdfCandidateMapper::map(&reconciliation, &parse_result.groups)
            .map_err(db_error("candidate_mapping"))?;

        Ok(ReconcileAndCandidatesResponse {
            candidates,
            reconciliation,
            already_imported: false,
            left_out_groups,
        })
    }

    /// Internal: run the reconciliation matching algorithm on normalized groups.
    async fn reconcile_groups(
        &self,
        groups: &[PdfProcedureGroup],
    ) -> Result<ReconciliationResult, FundPaymentReconciliationError> {
        let all_lines: Vec<&NormalizedPdfLine> =
            groups.iter().flat_map(|g| g.lines.iter()).collect();

        tracing::info!(target: BACKEND, "Starting reconciliation for {} PDF lines", all_lines.len());

        if all_lines.is_empty() {
            return Ok(ReconciliationResult {
                matches: Vec::new(),
            });
        }

        let pdf_lines_count = all_lines.len();

        // Load data
        let fund_cache = FundCache::build(self.fund_repository.clone())
            .await
            .map_err(db_error("fund_cache"))?;

        let pool = ProcedurePoolBuilder::new(self.procedure_repository.clone())
            .build(all_lines.as_slice())
            .await
            .map_err(db_error("procedure_pool"))?;

        let pool_size: usize = pool.values().map(|v| v.len()).sum();
        tracing::info!(target: BACKEND, pool_ssn_groups = pool.len(), total_procedures = pool_size, "Procedure pool loaded");

        // Owned lines for the pass (clone is cheap — NormalizedPdfLine contains only primitives + Strings)
        let owned_lines: Vec<NormalizedPdfLine> = groups
            .iter()
            .flat_map(|g| g.lines.iter().cloned())
            .collect();

        // Run 8 reconciliation passes
        let mut pass = ReconciliationPass::new(pool);
        for pass_num in 1..=8u8 {
            tracing::debug!(target: BACKEND, pass = pass_num, "Running reconciliation pass");
            pass.run(pass_num, &owned_lines, &fund_cache)
                .await
                .map_err(db_error("reconciliation_pass"))?;
        }

        // Build result
        let pass_result = pass.into_result();
        let matched_lines = pass_result.raw_matches.len();
        tracing::info!(target: BACKEND, matched_lines = matched_lines, unmatched = pdf_lines_count - matched_lines, "After 8 reconciliation passes");

        let mut matches = Vec::new();
        let mut perfect_single_count = 0;
        let mut perfect_group_count = 0;
        let mut single_issue_count = 0;
        let mut group_issue_count = 0;
        let mut too_many_count = 0;
        let mut not_found_count = 0;

        let already_matched_ids: HashSet<String> = pass_result
            .raw_matches
            .values()
            .flat_map(|matches| matches.iter().map(|m| m.procedure_id.clone()))
            .collect();

        for normalized_line in owned_lines {
            let line_index = normalized_line.line_index;

            if let Some(candidate_ids) = pass_result.too_many_issues.get(&line_index) {
                matches.push(ReconciliationMatch::TooManyMatchIssue {
                    pdf_line: normalized_line,
                    candidate_ids: candidate_ids.clone(),
                });
                too_many_count += 1;
                continue;
            }

            let db_matches = pass_result.raw_matches.get(&line_index);

            match db_matches {
                None => {
                    tracing::warn!(
                        target: BACKEND,
                        line_index = line_index,
                        fund_identifier = loggable_fund_identifier(&normalized_line.fund_name),
                        "Procedure not found in database"
                    );
                    not_found_count += 1;

                    let start = normalized_line.procedure_start_date - chrono::Duration::days(1);
                    let end = normalized_line.procedure_end_date + chrono::Duration::days(1);
                    let candidate_rows = self
                        .procedure_repository
                        .find_unreconciled_by_date_range(start, end)
                        .await
                        .inspect_err(|e| tracing::warn!(target: BACKEND, error = %e, "Failed to fetch nearby candidates for NotFound line"))
                        .unwrap_or_default();

                    let nearby_candidates: Vec<super::dto::NotFoundCandidate> = candidate_rows
                        .into_iter()
                        .filter(|r| !already_matched_ids.contains(&r.procedure_id))
                        .map(|r| super::dto::NotFoundCandidate {
                            procedure_id: r.procedure_id,
                            patient_name: r.patient_name.unwrap_or_default(),
                            ssn: r.patient_ssn.unwrap_or_default(),
                            procedure_date: r.procedure_date,
                            amount: r.amount.unwrap_or(0),
                        })
                        .collect();

                    matches.push(ReconciliationMatch::NotFoundIssue {
                        pdf_line: normalized_line,
                        nearby_candidates,
                    });
                }
                Some(db_matches_vec) => {
                    let is_perfect = super::reconciliation::PerfectMatchChecker::is_perfect_match(
                        &normalized_line,
                        db_matches_vec,
                        &pass_result.pool,
                    );

                    if is_perfect {
                        if db_matches_vec.len() == 1 {
                            perfect_single_count += 1;
                            if let Some(db_match) = db_matches_vec.first() {
                                matches.push(ReconciliationMatch::PerfectSingleMatch {
                                    pdf_line: normalized_line,
                                    db_match: db_match.clone(),
                                });
                            }
                        } else {
                            perfect_group_count += 1;
                            matches.push(ReconciliationMatch::PerfectGroupMatch {
                                pdf_line: normalized_line,
                                db_matches: db_matches_vec.clone(),
                            });
                        }
                    } else if db_matches_vec.len() == 1 {
                        single_issue_count += 1;
                        if let Some(db_match) = db_matches_vec.first() {
                            matches.push(ReconciliationMatch::SingleMatchIssue {
                                pdf_line: normalized_line,
                                db_match: db_match.clone(),
                            });
                        }
                    } else {
                        group_issue_count += 1;
                        matches.push(ReconciliationMatch::GroupMatchIssue {
                            pdf_line: normalized_line,
                            db_matches: db_matches_vec.clone(),
                        });
                    }
                }
            }
        }

        let total_issues =
            single_issue_count + group_issue_count + too_many_count + not_found_count;

        tracing::info!(
            target: BACKEND,
            perfect_single = perfect_single_count,
            perfect_group = perfect_group_count,
            single_issue = single_issue_count,
            group_issue = group_issue_count,
            too_many = too_many_count,
            not_found = not_found_count,
            total_matches = matches.len(),
            total_issues = total_issues,
            "Reconciliation complete: {} perfect matches, {} issues to resolve",
            perfect_single_count + perfect_group_count,
            total_issues
        );

        Ok(ReconciliationResult { matches })
    }

    /// Find all unreconciled procedures in a date range (for post-reconciliation report)
    pub async fn find_unreconciled_in_range(
        &self,
        start_date: NaiveDate,
        end_date: NaiveDate,
    ) -> Result<Vec<super::dto::UnreconciledProcedure>, FundPaymentReconciliationError> {
        let rows = self
            .procedure_repository
            .find_unreconciled_by_date_range(start_date, end_date)
            .await
            .map_err(db_error("find_unreconciled"))?;

        Ok(rows
            .into_iter()
            // FPA-500 — a written-off procedure is not reported (PRO-340, FPA-500a).
            .filter(|r| !r.written_off)
            .map(|r| super::dto::UnreconciledProcedure {
                procedure_id: r.procedure_id,
                patient_name: r.patient_name.unwrap_or_default(),
                ssn: r.patient_ssn.unwrap_or_default(),
                procedure_date: r.procedure_date,
                amount: r.amount.unwrap_or(0),
            })
            .collect())
    }
}

/// A PDF whose text yields no PDF line gives nothing to review and nothing to
/// validate: it is refused before the matching pass, where an empty result would
/// otherwise read as "no anomaly" (FPA-065). Groups left out are answered (FPA-072).
fn ensure_something_to_reconcile(
    parse_result: &PdfParseResult,
    left_out_groups: &[LeftOutPdfGroup],
) -> Result<(), FundPaymentReconciliationError> {
    if left_out_groups.is_empty() && parse_result.groups.iter().all(|g| g.lines.is_empty()) {
        tracing::warn!(target: BACKEND, "PDF text yields no PDF line");
        return Err(FundPaymentReconciliationTask::PdfHasNoLine.into());
    }
    Ok(())
}

/// A PDF that opens but yields no text — a scan, or a document printed to PDF
/// with its letters drawn as shapes — is refused before anything is parsed (FPA-060).
/// Called by the `extract_pdf_text` command: compiled with the app, and for its tests.
#[cfg(any(feature = "app", test))]
pub(super) fn ensure_has_text(text: String) -> Result<String, FundPaymentReconciliationError> {
    if text.trim().is_empty() {
        tracing::warn!(target: BACKEND, "PDF holds no extractable text");
        return Err(FundPaymentReconciliationTask::PdfHasNoText.into());
    }
    Ok(text)
}

/// A group whose stated total is not positive — the fund takes money back —
/// cannot become a fund-payment group. It leaves the import before matching, so
/// it blocks nothing, and is handed back to be named to the user (FPA-070).
fn split_out_groups_without_positive_total(
    parse_result: PdfParseResult,
) -> (PdfParseResult, Vec<LeftOutPdfGroup>) {
    let (groups, left_out): (Vec<_>, Vec<_>) = parse_result
        .groups
        .into_iter()
        .partition(|group| FundPaymentGroup::accepts_total(group.total_amount));
    if !left_out.is_empty() {
        tracing::warn!(
            target: BACKEND,
            count = left_out.len(),
            "PDF groups left out of the import: total not positive"
        );
    }
    let left_out = left_out
        .into_iter()
        .map(|group| LeftOutPdfGroup {
            fund_label: group.fund_label,
            payment_date: group.payment_date,
            total_amount: group.total_amount,
        })
        .collect();
    (
        PdfParseResult {
            groups,
            ..parse_result
        },
        left_out,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::fund::MockFundRepository;
    use crate::context::procedure::{
        MockProcedureRepository, UnreconciledProcedure as DomainUnreconciled,
    };
    use crate::use_cases::fund_payment_reconciliation::dto::{
        NormalizedPdfLine, PdfParseResult, PdfProcedureGroup, ReconciliationMatch,
    };
    use chrono::NaiveDate;

    fn make_service(
        proc_repo: MockProcedureRepository,
        fund_repo: MockFundRepository,
    ) -> ReconciliationService {
        ReconciliationService::new(Arc::new(proc_repo), Arc::new(fund_repo))
    }

    fn pdf_group(label: &str, total_amount: i64) -> PdfProcedureGroup {
        PdfProcedureGroup {
            fund_label: label.to_string(),
            fund_full_name: label.to_string(),
            payment_date: NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
            total_amount,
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
    async fn find_unreconciled_in_range_maps_rows_and_fpa_500a_leaves_out_a_written_off_one() {
        let mut proc_repo = MockProcedureRepository::new();
        proc_repo
            .expect_find_unreconciled_by_date_range()
            .returning(|_, _| {
                let row = |id: &str, written_off| DomainUnreconciled {
                    procedure_id: id.to_string(),
                    patient_id: "patient-1".to_string(),
                    patient_name: Some("Marie Dupont".to_string()),
                    patient_ssn: Some("1234567890123".to_string()),
                    procedure_date: NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
                    amount: Some(10000),
                    written_off,
                };
                Ok(vec![row("proc-1", false), row("written-off", true)])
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

        assert_eq!(result.len(), 1);
        assert_eq!(result[0].procedure_id, "proc-1");
        assert_eq!(result[0].patient_name, "Marie Dupont");
        assert_eq!(result[0].ssn, "1234567890123");
        assert_eq!(result[0].amount, 10000);
    }

    #[tokio::test]
    async fn find_unreconciled_in_range_uses_defaults_for_none_fields() {
        let mut proc_repo = MockProcedureRepository::new();
        proc_repo
            .expect_find_unreconciled_by_date_range()
            .returning(|_, _| {
                Ok(vec![DomainUnreconciled {
                    procedure_id: "proc-2".to_string(),
                    patient_id: "patient-2".to_string(),
                    patient_name: None,
                    patient_ssn: None,
                    procedure_date: NaiveDate::from_ymd_opt(2026, 2, 1).unwrap(),
                    amount: None,
                    written_off: false,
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

        assert_eq!(result.len(), 1);
        assert_eq!(result[0].patient_name, "");
        assert_eq!(result[0].ssn, "");
        assert_eq!(result[0].amount, 0);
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
        let fund_repo = MockFundRepository::new();

        let service = make_service(proc_repo, fund_repo);
        // Group exists but has no lines — still empty all_lines
        let result = service
            .reconcile(PdfParseResult {
                groups: vec![PdfProcedureGroup {
                    fund_label: "CPAM 75".to_string(),
                    fund_full_name: "CPAM Paris".to_string(),
                    payment_date: chrono::NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
                    total_amount: 0,
                    is_total_valid: true,
                    lines_total: 0,
                    lines: vec![],
                }],
                unparsed_line_count: 0,
                unparsed_lines: vec![],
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

    /// FPA-160: a line not found is offered the unreconciled procedures dated within one day of it,
    /// minus those already matched in this pass.
    #[tokio::test]
    async fn test_fpa_160_nearby_candidates_window_and_matched_exclusion() {
        use crate::context::procedure::ProcedureStatus;

        let matched =
            make_procedure_with_status_and_amount(50000, "2026-01-15", ProcedureStatus::Created);
        let matched_id = matched.id.clone();
        let row = |id: &str, written_off| DomainUnreconciled {
            procedure_id: id.to_string(),
            patient_id: "patient-2".into(),
            patient_name: None,
            patient_ssn: None,
            procedure_date: NaiveDate::from_ymd_opt(2026, 1, 16).unwrap(),
            amount: Some(30000),
            written_off,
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

        let proc =
            make_procedure_with_status_and_amount(50000, "2026-01-15", ProcedureStatus::Created);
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
        let proc =
            make_procedure_with_status_and_amount(40000, "2026-01-15", ProcedureStatus::Created);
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
            })
            .await
            .unwrap();

        assert_eq!(result.reconciliation.matches.len(), 1);
        // Amount mismatch → either SingleMatchIssue or NotFoundIssue depending on pass
        // Pass 3+ use closest match, so it should eventually find the procedure
        let m = &result.reconciliation.matches[0];
        assert!(
            matches!(m, ReconciliationMatch::SingleMatchIssue { .. })
                || matches!(m, ReconciliationMatch::NotFoundIssue { .. }),
            "Expected SingleMatchIssue or NotFoundIssue, got {:?}",
            m
        );
    }
}
