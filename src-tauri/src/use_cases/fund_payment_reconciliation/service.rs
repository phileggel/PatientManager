use crate::context::fund::{FundPaymentGroup, FundPaymentRepository, FundRepository};
use crate::context::patient::PatientRepository;
use crate::context::procedure::{
    ProcedureRefundRepository, ProcedureRepository, UnreconciledProcedure,
};
use crate::shared::logger::BACKEND;
use chrono::NaiveDate;
/// Main reconciliation service - orchestration layer
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use super::data::{FundCache, ProcedurePoolBuilder};
use super::dto::{
    AlreadyImportedPdfGroup, DbMatch, LeftOutPdfGroup, LineRefundSources, NormalizedPdfLine,
    PdfDateRange, PdfParseResult, PdfProcedureGroup, ReconcileAndCandidatesResponse,
    ReconciliationMatch, ReconciliationResult, UnreadPdfGroup,
};
use super::error::{FundPaymentReconciliationError, FundPaymentReconciliationTask};
use super::fund_label::loggable_fund_identifier;
use super::link_corrections::linked_differences;
use super::output::statement_recap::StatementRecap;
use super::output::PdfCandidateMapper;
use super::reconciliation::ReconciliationPass;
use super::unread_groups::split_out_unread_groups;

/// Translate an infra/repository failure held directly by the reconciliation
/// service into the use-case catch-all. The underlying error is logged here;
/// the wire surface carries only `{ code: "DatabaseError" }`.
pub(super) fn db_error(
    context: &str,
) -> impl FnOnce(anyhow::Error) -> FundPaymentReconciliationError + '_ {
    move |e| {
        tracing::error!(target: BACKEND, error = %e, context, "Reconciliation infra failure");
        FundPaymentReconciliationTask::DatabaseError.into()
    }
}

/// A group of the statement that is not already imported.
pub(super) struct GroupToReconcile {
    pub(super) group: PdfProcedureGroup,
    /// The recorded payments equal to it that stood for other groups (FPA-061).
    pub(super) recorded_for_others: Vec<String>,
}

pub struct ReconciliationService {
    pub(super) procedure_repository: Arc<dyn ProcedureRepository>,
    fund_repository: Arc<dyn FundRepository>,
    fund_payment_repository: Arc<dyn FundPaymentRepository>,
    pub(super) patient_repository: Arc<dyn PatientRepository>,
    pub(super) refund_repository: Arc<dyn ProcedureRefundRepository>,
}

impl ReconciliationService {
    pub fn new(
        procedure_repository: Arc<dyn ProcedureRepository>,
        fund_repository: Arc<dyn FundRepository>,
        fund_payment_repository: Arc<dyn FundPaymentRepository>,
        patient_repository: Arc<dyn PatientRepository>,
        refund_repository: Arc<dyn ProcedureRefundRepository>,
    ) -> Self {
        Self {
            procedure_repository,
            fund_repository,
            fund_payment_repository,
            patient_repository,
            refund_repository,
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

        // FPA-053, FPA-079, FPA-074 — read before any group is set aside: their lines count too.
        let pdf_date_range = PdfDateRange::of(&parse_result);

        // FPA-070 — groups that can never become a fund-payment group leave before matching.
        let (parse_result, left_out_groups) = split_out_groups_without_positive_total(parse_result);
        // FPA-073 — nor do the groups that could not be read reach the matching.
        let (parse_result, unread_groups) = split_out_unread_groups(parse_result);
        ensure_something_to_reconcile(&parse_result, &left_out_groups, &unread_groups)?;

        // FPA-051 — nor do the groups already imported reach the matching.
        let fund_cache = FundCache::build(self.fund_repository.clone())
            .await
            .map_err(db_error("fund_cache"))?;
        let (groups, already_imported_groups) = self
            .set_aside_imported_groups(parse_result.groups, &fund_cache)
            .await?;

        // FPA-054 — a line or a group that could not be read is still to be made known.
        let is_all_read = unread_groups.is_empty() && parse_result.unparsed_line_count == 0;

        // Run matching algorithm
        let reconciliation = self.reconcile_groups(&groups, &fund_cache).await?;

        // Group into fund payment candidates
        let candidates = PdfCandidateMapper::map(&reconciliation, &groups);

        Ok(ReconcileAndCandidatesResponse {
            recap: StatementRecap::of(&candidates),
            candidates,
            issue_count: reconciliation.issue_count() as u32,
            blocking_issue_count: reconciliation.blocking_issue_count() as u32,
            pdf_date_range,
            reconciliation,
            // FPA-058 — nothing is left to reconcile beside them, nor to enter by hand (FPA-054).
            already_imported: is_all_read
                && !already_imported_groups.is_empty()
                && groups.iter().all(|g| g.group.lines.is_empty()),
            already_imported_groups,
            left_out_groups,
            unread_groups,
        })
    }

    /// FPA-050 — split the groups a recorded fund-payment group already holds (same
    /// fund, payment date and total) from those to reconcile, in the order of the PDF.
    async fn set_aside_imported_groups(
        &self,
        groups: Vec<PdfProcedureGroup>,
        fund_cache: &FundCache,
    ) -> Result<(Vec<GroupToReconcile>, Vec<AlreadyImportedPdfGroup>), FundPaymentReconciliationError>
    {
        let mut equal_ids_of = Vec::with_capacity(groups.len());
        for group in &groups {
            // FPA-056 — any fund the label names; an unknown one has no recorded group.
            let mut equal_ids = Vec::new();
            for fund_id in fund_cache.fund_ids_of(&group.fund_label) {
                equal_ids.extend(
                    self.fund_payment_repository
                        .find_equal_group_ids(
                            &fund_id,
                            &group.payment_date.to_string(),
                            group.total_amount,
                        )
                        .await
                        .map_err(db_error("imported_groups"))?,
                );
            }
            equal_ids_of.push(equal_ids);
        }
        let imported_indexes = self.choose_imported(&groups, &equal_ids_of).await?;

        let (mut to_reconcile, mut imported) = (Vec::new(), Vec::new());
        for (index, (group, equal_ids)) in groups.into_iter().zip(equal_ids_of).enumerate() {
            if imported_indexes.contains(&index) {
                imported.push(AlreadyImportedPdfGroup {
                    fund_label: group.fund_label,
                    payment_date: group.payment_date,
                    total_amount: group.total_amount,
                });
            } else {
                // Its equal payments all stood for others: one left would have stood for it.
                to_reconcile.push(GroupToReconcile {
                    group,
                    recorded_for_others: equal_ids,
                });
            }
        }
        tracing::info!(target: BACKEND, count = imported.len(), "PDF groups already imported set aside");
        Ok((to_reconcile, imported))
    }

    /// FPA-061 — the groups the recorded payments stand for, one each: those known by a
    /// patient are given first, then each payment left takes the first group left.
    async fn choose_imported(
        &self,
        groups: &[PdfProcedureGroup],
        equal_ids_of: &[Vec<String>],
    ) -> Result<HashSet<usize>, FundPaymentReconciliationError> {
        let mut seen = HashSet::new();
        let equal_to: Vec<(&String, Vec<(usize, &PdfProcedureGroup)>)> = equal_ids_of
            .iter()
            .flatten()
            .filter(|id| seen.insert(*id))
            .map(|id| {
                let equal = groups
                    .iter()
                    .zip(equal_ids_of)
                    .enumerate()
                    .filter(|(_, (_, equal_ids))| equal_ids.contains(id))
                    .map(|(index, (group, _))| (index, group))
                    .collect();
                (id, equal)
            })
            .collect();
        let shared: Vec<String> = (equal_to.iter())
            .filter(|(_, equal)| equal.len() > 1)
            .map(|(id, _)| (*id).clone())
            .collect();
        let ssns_of = self.ssns_of_recorded(&shared).await?;

        let mut imported = HashSet::new();
        let mut left = Vec::new();
        for (id, equal) in equal_to {
            let is_known = |line: &NormalizedPdfLine| {
                (ssns_of.get(id)).is_some_and(|ssns| ssns.contains(&line.ssn))
            };
            let known = equal.iter().find(|(index, group)| {
                !imported.contains(index) && group.lines.iter().any(is_known)
            });
            match known {
                Some((index, _)) => {
                    imported.insert(*index);
                }
                None => left.push(equal),
            }
        }
        for equal in left {
            if let Some((index, _)) = equal.iter().find(|(index, _)| !imported.contains(index)) {
                imported.insert(*index);
            }
        }
        Ok(imported)
    }

    /// The SSNs of the patients each recorded payment paid for, by payment (BE-28).
    async fn ssns_of_recorded(
        &self,
        group_ids: &[String],
    ) -> Result<HashMap<String, HashSet<String>>, FundPaymentReconciliationError> {
        if group_ids.is_empty() {
            return Ok(HashMap::new());
        }
        let lines = self
            .fund_payment_repository
            .read_lines_of_groups(group_ids)
            .await
            .map_err(db_error("recorded_lines"))?;
        let procedure_ids: Vec<String> =
            lines.iter().map(|line| line.procedure_id.clone()).collect();
        let patient_of: HashMap<String, String> = self
            .procedure_repository
            .read_procedures_by_ids(&procedure_ids)
            .await
            .map_err(db_error("recorded_procedures"))?
            .into_iter()
            .map(|procedure| (procedure.id, procedure.patient_id))
            .collect();
        let patient_ids: Vec<String> = patient_of.values().cloned().collect();
        let ssn_of: HashMap<String, String> = self
            .patient_repository
            .read_patients_by_ids(&patient_ids)
            .await
            .map_err(db_error("recorded_patients"))?
            .into_iter()
            .filter_map(|patient| Some((patient.id, patient.ssn?)))
            .collect();

        let mut ssns_of: HashMap<String, HashSet<String>> = HashMap::new();
        for line in lines {
            let ssn = (patient_of.get(&line.procedure_id)).and_then(|id| ssn_of.get(id));
            if let Some(ssn) = ssn {
                let ssns = ssns_of.entry(line.fund_payment_group_id).or_default();
                ssns.insert(ssn.clone());
            }
        }
        Ok(ssns_of)
    }

    /// Internal: run the reconciliation matching algorithm on normalized groups.
    async fn reconcile_groups(
        &self,
        groups: &[GroupToReconcile],
        fund_cache: &FundCache,
    ) -> Result<ReconciliationResult, FundPaymentReconciliationError> {
        let all_lines: Vec<&NormalizedPdfLine> =
            groups.iter().flat_map(|g| g.group.lines.iter()).collect();

        tracing::info!(target: BACKEND, "Starting reconciliation for {} PDF lines", all_lines.len());

        if all_lines.is_empty() {
            return Ok(ReconciliationResult {
                matches: Vec::new(),
            });
        }

        let pdf_lines_count = all_lines.len();

        // FPA-041 — a negative line takes its waiting procedure only: the passes never see it.
        let mut waiting = self.waiting_procedures(&all_lines, fund_cache).await?;
        let matchable: Vec<&NormalizedPdfLine> = all_lines
            .iter()
            .copied()
            .filter(|line| line.amount >= 0)
            .collect();
        let pool = ProcedurePoolBuilder::new(self.procedure_repository.clone())
            .build(&matchable)
            .await
            .map_err(db_error("procedure_pool"))?;

        let pool_size: usize = pool.values().map(|v| v.len()).sum();
        tracing::info!(target: BACKEND, pool_ssn_groups = pool.len(), total_procedures = pool_size, "Procedure pool loaded");

        // Owned lines for the pass (clone is cheap — NormalizedPdfLine contains only primitives + Strings)
        let matchable: Vec<NormalizedPdfLine> = matchable.into_iter().cloned().collect();

        // Run 8 reconciliation passes
        let mut pass = ReconciliationPass::new(pool);
        for pass_num in 1..=8u8 {
            tracing::debug!(target: BACKEND, pass = pass_num, "Running reconciliation pass");
            pass.run(pass_num, &matchable, fund_cache)
                .await
                .map_err(db_error("reconciliation_pass"))?;
        }

        // Build result
        let pass_result = pass.into_result();
        let matched_lines = pass_result.raw_matches.len();
        tracing::info!(target: BACKEND, matched_lines = matched_lines, unmatched = pdf_lines_count - matched_lines, "After 8 reconciliation passes");

        let mut matches = Vec::new();

        let already_matched_ids: HashSet<String> = pass_result
            .raw_matches
            .values()
            .flat_map(|matches| matches.iter().map(|m| m.procedure_id.clone()))
            .collect();

        for normalized_line in all_lines.into_iter().cloned() {
            let line_index = normalized_line.line_index;

            if let Some(db_match) = waiting.remove(&line_index) {
                matches.push(ReconciliationMatch::PerfectSingleMatch {
                    pdf_line: normalized_line,
                    db_match,
                });
                continue;
            }

            if let Some(candidate_ids) = pass_result.too_many_issues.get(&line_index) {
                matches.push(ReconciliationMatch::TooManyMatchIssue {
                    pdf_line: normalized_line,
                    candidate_ids: candidate_ids.clone(),
                });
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
                    // FPA-161 — a negative line is offered what it may take back instead.
                    let (nearby_candidates, refund_sources) = if normalized_line.amount < 0 {
                        let sources = self.refund_sources(&normalized_line, fund_cache).await?;
                        (Vec::new(), sources)
                    } else {
                        let nearby = self
                            .nearby_candidates(&normalized_line, &already_matched_ids, fund_cache)
                            .await;
                        (nearby, LineRefundSources::default())
                    };

                    matches.push(ReconciliationMatch::NotFoundIssue {
                        pdf_line: normalized_line,
                        nearby_candidates,
                        refund_sources,
                        ssn_holder: None,
                    });
                }
                Some(db_matches_vec) => {
                    let is_perfect = super::reconciliation::PerfectMatchChecker::is_perfect_match(
                        &normalized_line,
                        db_matches_vec,
                        &pass_result.pool,
                    );

                    matches.push(matched_line(normalized_line, db_matches_vec, is_perfect));
                }
            }
        }

        self.name_ssn_holders(&mut matches).await?;
        log_outcome(&matches);

        Ok(ReconciliationResult { matches })
    }

    /// The procedures dated around a line no match was found for, to choose from.
    async fn nearby_candidates(
        &self,
        line: &NormalizedPdfLine,
        already_matched_ids: &HashSet<String>,
        fund_cache: &FundCache,
    ) -> Vec<super::dto::NotFoundCandidate> {
        let start = line.procedure_start_date - chrono::Duration::days(1);
        let end = line.procedure_end_date + chrono::Duration::days(1);
        let candidate_rows = self
            .procedure_repository
            .find_unreconciled_by_date_range(start, end)
            .await
            .inspect_err(|e| tracing::warn!(target: BACKEND, error = %e, "Failed to fetch nearby candidates for NotFound line"))
            .unwrap_or_default();

        let line_funds = fund_cache.fund_ids_of(&line.fund_name);
        candidate_rows
            .into_iter()
            // FPA-042 — a negative procedure is for a negative line only.
            .filter(|r| r.amount.unwrap_or(0) >= 0)
            .filter(|r| !already_matched_ids.contains(&r.procedure_id))
            .map(|r| {
                let amount = r.amount.unwrap_or(0);
                super::dto::NotFoundCandidate {
                    differences: linked_differences(
                        amount,
                        r.fund_id.as_deref(),
                        line.amount,
                        &line_funds,
                    ),
                    procedure_id: r.procedure_id,
                    patient_name: r.patient_name.unwrap_or_default(),
                    ssn: r.patient_ssn.unwrap_or_default(),
                    procedure_date: r.procedure_date,
                    fund_id: r.fund_id,
                    expected_payment_method: r.expected_payment_method,
                    amount,
                    gap: amount - line.amount,
                    is_other_patients: false,
                }
            })
            .collect()
    }

    /// Find all unreconciled procedures in a date range (for post-reconciliation report)
    pub async fn find_unreconciled_in_range(
        &self,
        start_date: NaiveDate,
        end_date: NaiveDate,
    ) -> Result<super::dto::UnreconciledReport, FundPaymentReconciliationError> {
        let rows = self
            .procedure_repository
            .find_unreconciled_by_date_range(start_date, end_date)
            .await
            .map_err(db_error("find_unreconciled"))?;

        Ok(rows
            .into_iter()
            .filter(UnreconciledProcedure::is_reported)
            .map(|r| super::dto::UnreconciledProcedure {
                procedure_id: r.procedure_id,
                patient_name: r.patient_name.unwrap_or_default(),
                ssn: r.patient_ssn.unwrap_or_default(),
                procedure_date: r.procedure_date,
                amount: r.amount.unwrap_or(0),
            })
            .collect::<Vec<_>>()
            .into())
    }
}

/// What a line with matches is: one procedure or several, perfect or with an anomaly.
fn matched_line(
    pdf_line: NormalizedPdfLine,
    db_matches: &[DbMatch],
    is_perfect: bool,
) -> ReconciliationMatch {
    match (db_matches, is_perfect) {
        ([db_match], true) => ReconciliationMatch::PerfectSingleMatch {
            pdf_line,
            db_match: db_match.clone(),
        },
        ([db_match], false) => ReconciliationMatch::SingleMatchIssue {
            pdf_line,
            db_match: db_match.clone(),
        },
        (_, true) => ReconciliationMatch::PerfectGroupMatch {
            pdf_line,
            db_matches: db_matches.to_vec(),
        },
        (_, false) => ReconciliationMatch::GroupMatchIssue {
            pdf_line,
            db_matches: db_matches.to_vec(),
        },
    }
}

/// Logs how many lines ended in each outcome.
fn log_outcome(matches: &[ReconciliationMatch]) {
    let (mut perfect_single, mut perfect_group) = (0, 0);
    let (mut single_issue, mut group_issue, mut too_many, mut not_found) = (0, 0, 0, 0);
    for line in matches {
        match line {
            ReconciliationMatch::PerfectSingleMatch { .. } => perfect_single += 1,
            ReconciliationMatch::PerfectGroupMatch { .. } => perfect_group += 1,
            ReconciliationMatch::SingleMatchIssue { .. } => single_issue += 1,
            ReconciliationMatch::GroupMatchIssue { .. } => group_issue += 1,
            ReconciliationMatch::TooManyMatchIssue { .. } => too_many += 1,
            ReconciliationMatch::NotFoundIssue { .. } => not_found += 1,
        }
    }
    let total_issues = single_issue + group_issue + too_many + not_found;

    tracing::info!(
        target: BACKEND,
        perfect_single,
        perfect_group,
        single_issue,
        group_issue,
        too_many,
        not_found,
        total_matches = matches.len(),
        total_issues,
        "Reconciliation complete: {} perfect matches, {} issues to resolve",
        perfect_single + perfect_group,
        total_issues
    );
}

/// A PDF whose text yields no PDF line gives nothing to review and nothing to
/// validate: it is refused before the matching pass, where an empty result would
/// otherwise read as "no anomaly" (FPA-065). Groups left out or not read are answered
/// (FPA-072), and so are lines no total closes (FPA-035).
fn ensure_something_to_reconcile(
    parse_result: &PdfParseResult,
    left_out_groups: &[LeftOutPdfGroup],
    unread_groups: &[UnreadPdfGroup],
) -> Result<(), FundPaymentReconciliationError> {
    if left_out_groups.is_empty()
        && unread_groups.is_empty()
        && parse_result.unclosed_dates.is_none()
        && parse_result.groups.iter().all(|g| g.lines.is_empty())
    {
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
/// it blocks nothing, and is handed back to be named to the user (FPA-070, FPA-078).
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
