/// Group reconciliation results into fund payment candidates.
use crate::use_cases::fund_payment_reconciliation::dto::{
    CandidateLine, DbMatch, FundPaymentGroupCandidate, ReconciliationMatch, ReconciliationResult,
};
use crate::use_cases::fund_payment_reconciliation::service::GroupToReconcile;
use std::collections::HashMap;

pub(crate) struct PdfCandidateMapper;

impl PdfCandidateMapper {
    /// One candidate per group that has lines, with the procedures its own lines found
    /// (FPA-022), in the order of the groups in the statement (FPA-260).
    pub(crate) fn map(
        reconciliation: &ReconciliationResult,
        groups: &[GroupToReconcile],
    ) -> Vec<FundPaymentGroupCandidate> {
        let found_of: HashMap<u32, &[DbMatch]> =
            reconciliation.matches.iter().map(found_for_line).collect();

        groups
            .iter()
            .filter(|to_reconcile| !to_reconcile.group.lines.is_empty())
            .map(|to_reconcile| {
                let group = &to_reconcile.group;
                let found = |line_index: u32| {
                    found_of
                        .get(&line_index)
                        .copied()
                        .unwrap_or_default()
                        .iter()
                };
                let matched_amount = (group.lines.iter())
                    .flat_map(|line| found(line.line_index))
                    .filter_map(|found| found.amount)
                    .sum();
                let lines = (group.lines.iter())
                    .map(|line| CandidateLine {
                        line_index: line.line_index,
                        procedure_start_date: line.procedure_start_date,
                        procedure_end_date: line.procedure_end_date,
                        amount: line.amount,
                        procedure_ids: found(line.line_index)
                            .map(|found| found.procedure_id.clone())
                            .collect(),
                    })
                    .collect();
                FundPaymentGroupCandidate {
                    fund_label: group.fund_label.clone(),
                    payment_date: group.payment_date,
                    total_amount: group.total_amount,
                    matched_amount,
                    is_fully_covered: group.total_amount == matched_amount,
                    lines,
                    recorded_for_others: to_reconcile.recorded_for_others.clone(),
                }
            })
            .collect()
    }
}

/// A line, by its index, and the procedures the matching gave it.
fn found_for_line(found: &ReconciliationMatch) -> (u32, &[DbMatch]) {
    match found {
        ReconciliationMatch::PerfectSingleMatch { pdf_line, db_match }
        | ReconciliationMatch::SingleMatchIssue { pdf_line, db_match } => {
            (pdf_line.line_index, std::slice::from_ref(db_match))
        }
        ReconciliationMatch::PerfectGroupMatch {
            pdf_line,
            db_matches,
        }
        | ReconciliationMatch::GroupMatchIssue {
            pdf_line,
            db_matches,
        } => (pdf_line.line_index, db_matches),
        ReconciliationMatch::NotFoundIssue { pdf_line, .. }
        | ReconciliationMatch::TooManyMatchIssue { pdf_line, .. } => (pdf_line.line_index, &[]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::use_cases::fund_payment_reconciliation::dto::{
        AnomalyType, NormalizedPdfLine, PdfProcedureGroup,
    };
    use chrono::NaiveDate;

    fn make_line(fund: &str, amount: i64) -> NormalizedPdfLine {
        NormalizedPdfLine {
            line_index: 0,
            payment_date: NaiveDate::from_ymd_opt(2025, 5, 15).unwrap(),
            invoice_number: "001".to_string(),
            fund_name: fund.to_string(),
            patient_name: "Test".to_string(),
            ssn: "1234".to_string(),
            nature: "SF".to_string(),
            procedure_start_date: NaiveDate::from_ymd_opt(2025, 5, 10).unwrap(),
            procedure_end_date: NaiveDate::from_ymd_opt(2025, 5, 10).unwrap(),
            is_period: false,
            amount,
        }
    }

    fn make_db_match(id: &str, amount: i64) -> DbMatch {
        DbMatch {
            procedure_id: id.to_string(),
            procedure_date: NaiveDate::from_ymd_opt(2025, 5, 10).unwrap(),
            fund_id: None,
            amount: Some(amount),
            anomalies: vec![],
        }
    }

    /// A group of one line.
    fn group_of(line: &NormalizedPdfLine, total_amount: i64) -> GroupToReconcile {
        GroupToReconcile {
            group: PdfProcedureGroup {
                fund_label: line.fund_name.clone(),
                fund_full_name: line.fund_name.clone(),
                payment_date: line.payment_date,
                total_amount,
                is_read: true,
                is_total_valid: true,
                lines_total: total_amount,
                lines: vec![line.clone()],
            },
            recorded_for_others: vec![],
        }
    }

    #[test]
    fn test_empty_result() {
        let result = ReconciliationResult { matches: vec![] };
        let candidates = PdfCandidateMapper::map(&result, &[]);
        assert_eq!(candidates.len(), 0);
    }

    #[test]
    fn fpa_260_the_candidates_are_in_the_order_of_the_statement() {
        let labels: Vec<String> = (0..12).rev().map(|n| format!("Fund {n}")).collect();
        let lines: Vec<_> = (0..)
            .zip(&labels)
            .map(|(line_index, label)| NormalizedPdfLine {
                line_index,
                ..make_line(label, 1)
            })
            .collect();
        let groups: Vec<_> = lines.iter().map(|line| group_of(line, 1)).collect();
        let not_found = |line: &NormalizedPdfLine| ReconciliationMatch::NotFoundIssue {
            pdf_line: line.clone(),
            nearby_candidates: vec![],
            refund_sources: Default::default(),
            ssn_holder: None,
        };
        let result = ReconciliationResult {
            matches: lines.iter().rev().map(not_found).collect(),
        };

        let candidates = PdfCandidateMapper::map(&result, &groups);

        let order: Vec<_> = candidates.into_iter().map(|c| c.fund_label).collect();
        assert_eq!(order, labels);
    }

    #[test]
    fn test_perfect_single_match_creates_candidate() {
        let pdf_line = make_line("CPAM 93", 50000);
        let db_match = make_db_match("proc-1", 50000);
        let groups = vec![group_of(&pdf_line, 50000)];
        let result = ReconciliationResult {
            matches: vec![ReconciliationMatch::PerfectSingleMatch { pdf_line, db_match }],
        };
        let candidates = PdfCandidateMapper::map(&result, &groups);
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].lines[0].procedure_ids, ["proc-1"]);
        assert_eq!(candidates[0].matched_amount, 50000);
        assert!(candidates[0].is_fully_covered);
    }

    #[test]
    fn test_perfect_group_match_includes_all_procedures() {
        let pdf_line = make_line("CPAM 93", 80000);
        let db_matches = vec![
            make_db_match("proc-a", 50000),
            make_db_match("proc-b", 30000),
        ];
        let groups = vec![group_of(&pdf_line, 80000)];
        let result = ReconciliationResult {
            matches: vec![ReconciliationMatch::PerfectGroupMatch {
                pdf_line,
                db_matches,
            }],
        };
        let candidates = PdfCandidateMapper::map(&result, &groups);
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].procedure_ids().count(), 2);
        assert_eq!(candidates[0].matched_amount, 80000);
        assert!(candidates[0].is_fully_covered);
    }

    #[test]
    fn test_single_match_issue_creates_candidate() {
        let pdf_line = make_line("CPAM 93", 50000);
        let db_match = DbMatch {
            procedure_id: "proc-1".to_string(),
            procedure_date: NaiveDate::from_ymd_opt(2025, 5, 10).unwrap(),
            fund_id: None,
            amount: Some(48000),
            anomalies: vec![AnomalyType::AmountMismatch],
        };
        let groups = vec![group_of(&pdf_line, 50000)];
        let result = ReconciliationResult {
            matches: vec![ReconciliationMatch::SingleMatchIssue { pdf_line, db_match }],
        };
        let candidates = PdfCandidateMapper::map(&result, &groups);
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].matched_amount, 48000);
        assert!(!candidates[0].is_fully_covered);
    }

    #[test]
    fn test_group_match_issue_includes_all_procedures() {
        let pdf_line = make_line("CPAM 93", 80000);
        let db_matches = vec![
            make_db_match("proc-x", 40000),
            make_db_match("proc-y", 40000),
        ];
        let groups = vec![group_of(&pdf_line, 80000)];
        let result = ReconciliationResult {
            matches: vec![ReconciliationMatch::GroupMatchIssue {
                pdf_line,
                db_matches,
            }],
        };
        let candidates = PdfCandidateMapper::map(&result, &groups);
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].procedure_ids().count(), 2);
    }

    #[test]
    fn test_not_found_issue_creates_empty_candidate() {
        let pdf_line = make_line("CPAM 93", 50000);
        let groups = vec![group_of(&pdf_line, 50000)];
        let result = ReconciliationResult {
            matches: vec![ReconciliationMatch::NotFoundIssue {
                pdf_line,
                nearby_candidates: vec![],
                refund_sources: Default::default(),
                ssn_holder: None,
            }],
        };
        let candidates = PdfCandidateMapper::map(&result, &groups);
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].procedure_ids().count(), 0);
        assert_eq!(candidates[0].total_amount, 50000);
    }

    #[test]
    fn test_too_many_match_issue_creates_empty_candidate() {
        let pdf_line = make_line("CPAM 93", 50000);
        let groups = vec![group_of(&pdf_line, 50000)];
        let result = ReconciliationResult {
            matches: vec![ReconciliationMatch::TooManyMatchIssue {
                pdf_line,
                candidate_ids: vec!["a".into(), "b".into()],
            }],
        };
        let candidates = PdfCandidateMapper::map(&result, &groups);
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].procedure_ids().count(), 0);
    }
}
