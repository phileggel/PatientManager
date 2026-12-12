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
#[path = "service_tests.rs"]
mod tests;
