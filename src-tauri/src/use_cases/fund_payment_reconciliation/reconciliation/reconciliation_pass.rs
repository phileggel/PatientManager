use super::anomaly_detector::AnomalyDetector;
use crate::context::procedure::Procedure;
use crate::shared::logger::BACKEND;
use crate::use_cases::fund_payment_reconciliation::core::{
    InternalAmount, ReconciliationProcessor, MAX_GROUP_CANDIDATES,
};
use crate::use_cases::fund_payment_reconciliation::data::FundCache;
use crate::use_cases::fund_payment_reconciliation::dto::{AnomalyType, DbMatch, NormalizedPdfLine};
use crate::use_cases::fund_payment_reconciliation::fund_label::loggable_fund_identifier;
/// State machine for a single reconciliation pass
use std::collections::{HashMap, HashSet};

/// Result of a single reconciliation pass
#[derive(Debug)]
pub(crate) struct PassResult {
    /// Successful matches grouped by PDF line index
    pub raw_matches: HashMap<u32, Vec<DbMatch>>,
    /// Lines with too many procedure candidates that need manual resolution
    pub too_many_issues: HashMap<u32, Vec<String>>,
    /// Remaining unmatched procedures in the pool
    pub pool: HashMap<String, Vec<Procedure>>,
}

/// Encapsulates all state for a reconciliation pass
/// Eliminates the need to pass 10+ parameters between methods
pub(crate) struct ReconciliationPass {
    raw_matches: HashMap<u32, Vec<DbMatch>>,
    pool: HashMap<String, Vec<Procedure>>,
    too_many_issues: HashMap<u32, Vec<String>>,
    matched_indices: HashSet<usize>,
}

impl ReconciliationPass {
    pub(crate) fn new(pool: HashMap<String, Vec<Procedure>>) -> Self {
        Self {
            raw_matches: HashMap::new(),
            pool,
            too_many_issues: HashMap::new(),
            matched_indices: HashSet::new(),
        }
    }

    /// The procedures of the line's patient dated in its period, the day before
    /// included on the passes that allow it. Cloned, so that the pool is not held.
    fn candidates_for(
        &self,
        line: &NormalizedPdfLine,
        use_date_minus_one: bool,
    ) -> anyhow::Result<Vec<Procedure>> {
        let (filter_start, filter_end) = if use_date_minus_one {
            (
                crate::use_cases::fund_payment_reconciliation::parsing::dates::subtract_one_day(
                    line.procedure_start_date,
                )?,
                line.procedure_end_date,
            )
        } else {
            (line.procedure_start_date, line.procedure_end_date)
        };

        // Clone procedures to avoid holding pool borrow
        let candidates = match self.pool.get(&line.ssn) {
            Some(procs) if !procs.is_empty() => procs
                .iter()
                .filter(|p| p.procedure_date >= filter_start && p.procedure_date <= filter_end)
                .cloned()
                .collect(),
            _ => Vec::new(),
        };
        Ok(candidates)
    }

    /// Run a single reconciliation pass
    pub(crate) async fn run(
        &mut self,
        pass: u8,
        normalized_lines: &[NormalizedPdfLine],
        fund_cache: &FundCache,
    ) -> anyhow::Result<()> {
        let is_period_pass = pass.is_multiple_of(2);
        let use_date_minus_one = pass >= 5;
        let require_exact_amount = pass <= 2 || (5..=6).contains(&pass);

        let pass_type = if is_period_pass { "period" } else { "single" };
        let amount_mode = if require_exact_amount {
            "exact"
        } else {
            "closest"
        };
        let date_mode = if use_date_minus_one {
            "minus-1-day"
        } else {
            "exact"
        };

        tracing::debug!(
            target: BACKEND,
            pass = pass,
            pass_type = pass_type,
            amount_mode = amount_mode,
            date_mode = date_mode,
            "Starting reconciliation pass"
        );

        let mut pass_matches = 0;
        let detector = AnomalyDetector::new(fund_cache);

        for (idx, normalized) in normalized_lines.iter().enumerate() {
            if self.matched_indices.contains(&idx) {
                continue;
            }
            if is_period_pass != normalized.is_period {
                continue;
            }

            let candidates_cloned = self.candidates_for(normalized, use_date_minus_one)?;
            if candidates_cloned.is_empty() {
                continue;
            }

            let base_anomalies = if use_date_minus_one {
                vec![AnomalyType::DateMismatch]
            } else {
                Vec::new()
            };
            let candidates_refs: Vec<&Procedure> = candidates_cloned.iter().collect();

            // The search below tries every combination, which many procedures forbid.
            if candidates_refs.len() > MAX_GROUP_CANDIDATES {
                let is_matched = self.match_among_many(
                    idx,
                    normalized,
                    &candidates_refs,
                    base_anomalies,
                    &detector,
                );
                pass_matches += usize::from(is_matched);
                continue;
            }

            let matched_ids = if is_period_pass {
                self.process_period_match(
                    idx,
                    normalized,
                    &candidates_refs,
                    base_anomalies,
                    require_exact_amount,
                    &detector,
                )?
            } else {
                self.process_single_match(
                    idx,
                    normalized,
                    &candidates_refs,
                    base_anomalies,
                    require_exact_amount,
                    use_date_minus_one,
                    &detector,
                )?
            };

            if let Some(ids) = matched_ids {
                self.withdraw_from_pool(&normalized.ssn, &ids);
                pass_matches += 1;
            }
        }

        let remaining = normalized_lines.len() - self.matched_indices.len();
        tracing::info!(
            target: BACKEND,
            pass = pass,
            pass_type = pass_type,
            amount_mode = amount_mode,
            date_mode = date_mode,
            matches_found = pass_matches,
            remaining_unmatched = remaining,
            "Reconciliation pass completed"
        );

        Ok(())
    }

    /// Settle a line with more procedures than the search tries: it takes those FPA-150
    /// or FPA-151 name, else it has too many matches and no later pass tries it again.
    /// Returns whether it took any.
    fn match_among_many(
        &mut self,
        idx: usize,
        normalized: &NormalizedPdfLine,
        candidates: &[&Procedure],
        anomalies: Vec<AnomalyType>,
        detector: &AnomalyDetector,
    ) -> bool {
        let taken = taken_among_many(normalized, candidates);
        if !taken.is_empty() {
            let ids = self.record_match(idx, normalized, &taken, anomalies, detector);
            self.withdraw_from_pool(&normalized.ssn, &ids);
            return true;
        }
        tracing::warn!(
            target: BACKEND,
            line_index = normalized.line_index,
            candidate_count = candidates.len(),
            max_allowed = MAX_GROUP_CANDIDATES,
            "Too many procedure candidates - unable to auto-resolve"
        );
        let candidate_ids = candidates.iter().map(|p| p.id.clone()).collect();
        self.too_many_issues
            .insert(normalized.line_index, candidate_ids);
        self.matched_indices.insert(idx);
        false
    }

    /// The procedures one line took are offered to no other (FPA-100).
    fn withdraw_from_pool(&mut self, ssn: &str, taken: &[String]) {
        if let Some(procedures) = self.pool.get_mut(ssn) {
            procedures.retain(|p| !taken.contains(&p.id));
        }
    }

    /// Process a period match
    fn process_period_match(
        &mut self,
        idx: usize,
        normalized: &NormalizedPdfLine,
        date_candidates: &[&Procedure],
        base_anomalies: Vec<AnomalyType>,
        require_exact_amount: bool,
        detector: &AnomalyDetector,
    ) -> anyhow::Result<Option<Vec<String>>> {
        let match_result = if require_exact_amount {
            ReconciliationProcessor::find_exact_combination(
                date_candidates,
                InternalAmount(normalized.amount),
            )
        } else {
            ReconciliationProcessor::find_best_combination(
                date_candidates,
                InternalAmount(normalized.amount),
            )
        };

        let Some((matched_procs, sum)) = match_result else {
            return Ok(None);
        };

        // Build matches and check anomalies
        let mut anomalies = base_anomalies.clone();
        if sum != InternalAmount(normalized.amount) {
            anomalies.push(AnomalyType::AmountMismatch);
            tracing::warn!(
                target: BACKEND,
                line_index = normalized.line_index,
                "Amount mismatch detected in period match"
            );
        }

        Ok(Some(self.record_match(
            idx,
            normalized,
            &matched_procs,
            anomalies,
            detector,
        )))
    }

    /// Give a line the procedures it takes, each with its differences; returns their ids.
    fn record_match(
        &mut self,
        idx: usize,
        normalized: &NormalizedPdfLine,
        matched_procs: &[&Procedure],
        anomalies: Vec<AnomalyType>,
        detector: &AnomalyDetector,
    ) -> Vec<String> {
        let db_matches = self.build_db_matches(normalized, matched_procs, anomalies, detector);

        tracing::debug!(
            target: BACKEND,
            line_index = normalized.line_index,
            procedure_count = matched_procs.len(),
            anomaly_count = db_matches.iter().map(|m| m.anomalies.len()).sum::<usize>(),
            "Match found"
        );

        let matched_ids: Vec<String> = matched_procs.iter().map(|p| p.id.clone()).collect();
        self.raw_matches.insert(normalized.line_index, db_matches);
        self.matched_indices.insert(idx);

        matched_ids
    }

    /// Process a single match
    #[allow(
        clippy::too_many_arguments,
        reason = "what a pass varies, one argument each"
    )]
    fn process_single_match(
        &mut self,
        idx: usize,
        normalized: &NormalizedPdfLine,
        date_candidates: &[&Procedure],
        base_anomalies: Vec<AnomalyType>,
        require_exact_amount: bool,
        use_date_minus_one: bool,
        detector: &AnomalyDetector,
    ) -> anyhow::Result<Option<Vec<String>>> {
        let single_match = if require_exact_amount {
            ReconciliationProcessor::find_single_exact_match(
                date_candidates,
                InternalAmount(normalized.amount),
            )
        } else {
            ReconciliationProcessor::find_single_closest_match(
                date_candidates,
                InternalAmount(normalized.amount),
            )
        };

        let Some(proc) = single_match else {
            return Ok(None);
        };

        let mut anomalies = base_anomalies.clone();

        let db_amount = proc.billed_amount;
        let db_internal = InternalAmount(db_amount);
        if db_internal != InternalAmount(normalized.amount) {
            anomalies.push(AnomalyType::AmountMismatch);
            tracing::warn!(
                target: BACKEND,
                line_index = normalized.line_index,
                procedure_id = %proc.id,
                "Amount mismatch detected in single match"
            );
        }

        if let Some(fa) = detector.fund_cache.check_fund_anomaly(normalized, proc) {
            anomalies.push(fa);
            tracing::warn!(
                target: BACKEND,
                line_index = normalized.line_index,
                procedure_id = %proc.id,
                fund_identifier = loggable_fund_identifier(&normalized.fund_name),
                anomaly_type = "FundMismatch",
                "Fund mismatch detected"
            );
        }

        if use_date_minus_one {
            tracing::debug!(
                target: BACKEND,
                line_index = normalized.line_index,
                procedure_id = %proc.id,
                pdf_date = %normalized.procedure_start_date,
                db_date = %proc.procedure_date,
                "Date mismatch (matched with -1 day)"
            );
        }

        tracing::debug!(
            target: BACKEND,
            line_index = normalized.line_index,
            procedure_id = %proc.id,
            anomaly_count = anomalies.len(),
            "Single match found"
        );

        self.raw_matches.insert(
            normalized.line_index,
            vec![DbMatch {
                procedure_id: proc.id.clone(),
                procedure_date: proc.procedure_date,
                fund_id: proc.fund_id.clone(),
                amount: Some(proc.billed_amount),
                anomalies,
            }],
        );

        self.matched_indices.insert(idx);

        Ok(Some(vec![proc.id.clone()]))
    }

    /// The match of each procedure taken, with its own fund difference.
    fn build_db_matches(
        &self,
        normalized: &NormalizedPdfLine,
        matched_procs: &[&Procedure],
        base_anomalies: Vec<AnomalyType>,
        detector: &AnomalyDetector,
    ) -> Vec<DbMatch> {
        let mut db_matches = Vec::new();

        for proc in matched_procs {
            let mut proc_anomalies = base_anomalies.clone();

            if let Some(fa) = detector.fund_cache.check_fund_anomaly(normalized, proc) {
                proc_anomalies.push(fa);
                tracing::warn!(
                    target: BACKEND,
                    line_index = normalized.line_index,
                    procedure_id = %proc.id,
                    fund_identifier = loggable_fund_identifier(&normalized.fund_name),
                    anomaly_type = "FundMismatch",
                    "Fund mismatch detected"
                );
            }

            db_matches.push(DbMatch {
                procedure_id: proc.id.clone(),
                procedure_date: proc.procedure_date,
                fund_id: proc.fund_id.clone(),
                amount: Some(proc.billed_amount),
                anomalies: proc_anomalies,
            });
        }

        db_matches
    }

    /// Destructure into results including the pool for perfect match checking
    pub(crate) fn into_result(self) -> PassResult {
        PassResult {
            raw_matches: self.raw_matches,
            too_many_issues: self.too_many_issues,
            pool: self.pool,
        }
    }
}

/// What a line takes among more procedures than the search tries: the only one of its
/// amount (FPA-150), else, for a period, all of them when they add up to it (FPA-151),
/// else none.
fn taken_among_many<'a>(
    line: &NormalizedPdfLine,
    candidates: &[&'a Procedure],
) -> Vec<&'a Procedure> {
    let exact: Vec<&Procedure> = (candidates.iter().copied())
        .filter(|p| p.billed_amount == line.amount)
        .collect();
    if exact.len() == 1 {
        return exact;
    }
    let total: i64 = candidates.iter().map(|p| p.billed_amount).sum();
    if line.is_period && total == line.amount {
        return candidates.to_vec();
    }
    Vec::new()
}

#[cfg(test)]
#[path = "reconciliation_pass_tests.rs"]
mod tests;
