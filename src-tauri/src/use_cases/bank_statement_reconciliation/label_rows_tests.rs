use super::*;
use crate::use_cases::bank_statement_reconciliation::{
    reconciliation::{
        compute_reconciliation,
        tests::{fund, line_on, link, mapping, no_open_procedures, statement},
        BankStatementReconciliationRepos,
    },
    BankStatementCorrection, FundAssignment,
};

/// The label rows the draft carries for a statement of these labels and amounts, where
/// "CPAM 93" is saved with its fund and "LOYER" is saved as rejected.
fn rows_of(lines: &[(&str, i64)], corrections: &[BankStatementCorrection]) -> Vec<LabelRow> {
    let parse_result = statement(
        lines
            .iter()
            .map(|(label, amount)| line_on("2026-01-15", label, *amount))
            .collect(),
    );
    let repos = BankStatementReconciliationRepos {
        mappings: &[mapping("CPAM 93", Some("fund-93")), mapping("LOYER", None)],
        groups: &[],
        funds: &[
            fund("fund-93", "93", "CPAM Bobigny"),
            fund("fund-75", "75", "CPAM Paris"),
        ],
        open_procedures: no_open_procedures(),
        wires: &[],
    };
    compute_reconciliation(&parse_result, &repos, corrections)
        .unwrap()
        .label_rows
}

fn row(label: &str, line_count: u32, total_amount: i64) -> LabelRow {
    LabelRow {
        label: label.to_string(),
        line_count,
        total_amount,
        fund_id: None,
        is_rejected: false,
        suggested_fund_id: None,
        suggested_fund_name: None,
    }
}

#[test]
fn labels_come_once_each_in_the_statement_s_order_with_their_lines_and_total() {
    let rows = rows_of(&[("LOYER", 1_000), ("CPAM 93", 2_000), ("LOYER", 500)], &[]);
    assert_eq!(
        rows,
        vec![
            LabelRow {
                is_rejected: true,
                ..row("LOYER", 2, 1_500)
            },
            LabelRow {
                fund_id: Some("fund-93".to_string()),
                ..row("CPAM 93", 1, 2_000)
            },
        ]
    );
}

#[test]
fn bas_036_an_unknown_label_has_a_suggestion_and_no_fund() {
    let rows = rows_of(&[("VIR CPAM75", 1_000)], &[]);
    assert_eq!(
        rows,
        vec![LabelRow {
            suggested_fund_id: Some("fund-75".to_string()),
            suggested_fund_name: Some("CPAM Paris".to_string()),
            ..row("VIR CPAM75", 1, 1_000)
        }]
    );
}

#[test]
fn bas_066_a_corrected_link_shows_on_its_label_s_row() {
    let rows = rows_of(
        &[("CPAM 93", 1_000), ("LOYER", 2_000)],
        &[
            BankStatementCorrection::LinkFund {
                bank_label: "CPAM 93".to_string(),
                assignment: FundAssignment::Rejected,
            },
            link("LOYER", "fund-75"),
        ],
    );
    assert_eq!(
        rows,
        vec![
            LabelRow {
                is_rejected: true,
                ..row("CPAM 93", 1, 1_000)
            },
            LabelRow {
                fund_id: Some("fund-75".to_string()),
                ..row("LOYER", 1, 2_000)
            },
        ]
    );
}
