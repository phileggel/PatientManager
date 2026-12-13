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

            let ssn_cloned = normalized.ssn.clone();
            let candidates_cloned = self.candidates_for(normalized, use_date_minus_one)?;
            if candidates_cloned.is_empty() {
                continue;
            }

            // Check for too many candidates
            if candidates_cloned.len() > MAX_GROUP_CANDIDATES {
                let candidate_ids: Vec<String> =
                    candidates_cloned.iter().map(|p| p.id.clone()).collect();
                tracing::warn!(
                    target: BACKEND,
                    line_index = normalized.line_index,
                    candidate_count = candidates_cloned.len(),
                    max_allowed = MAX_GROUP_CANDIDATES,
                    "Too many procedure candidates - unable to auto-resolve"
                );
                self.too_many_issues
                    .insert(normalized.line_index, candidate_ids);
                self.matched_indices.insert(idx);
                pass_matches += 1;
                continue;
            }

            let base_anomalies = if use_date_minus_one {
                vec![AnomalyType::DateMismatch]
            } else {
                Vec::new()
            };

            let candidates_refs: Vec<&Procedure> = candidates_cloned.iter().collect();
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

            // Cleanup pool after match processing
            if let Some(ids) = matched_ids {
                if let Some(pool_procs) = self.pool.get_mut(&ssn_cloned) {
                    pool_procs.retain(|p| !ids.contains(&p.id));
                }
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

        let db_matches =
            self.build_period_db_matches(normalized, &matched_procs, anomalies, detector);

        tracing::debug!(
            target: BACKEND,
            line_index = normalized.line_index,
            procedure_count = matched_procs.len(),
            anomaly_count = db_matches.iter().map(|m| m.anomalies.len()).sum::<usize>(),
            "Period match found"
        );

        let matched_ids: Vec<String> = matched_procs.iter().map(|p| p.id.clone()).collect();
        self.raw_matches.insert(normalized.line_index, db_matches);
        self.matched_indices.insert(idx);

        Ok(Some(matched_ids))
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

    /// Build DbMatch entries for a period match with fund anomaly checking
    fn build_period_db_matches(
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

#[cfg(test)]
#[path = "reconciliation_pass_tests.rs"]
mod tests;
