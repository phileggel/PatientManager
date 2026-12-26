use super::*;
use crate::use_cases::bank_statement_reconciliation::reconciliation::{
    compute_reconciliation,
    tests::{
        acknowledge, assign_groups, fund, group, line_on, mapping, no_open_procedures, statement,
    },
    BankStatementReconciliationRepos,
};

// The recap (#695): the matched lines with a settlement item, their full
// amount, and the lines partly paid. A left-aside line and a rejected one
// are not counted.
#[test]
fn test_recap_counts_each_kind_of_line() {
    let parse_result = statement(vec![
        line_on("2026-01-15", "CPAM93", 100_000), // auto-matched
        line_on("2026-01-16", "CPAM93", 80_000),  // partly paid
        line_on("2026-01-17", "CPAM93", 20_000),  // left aside
        line_on("2026-01-18", "LOYER", 75_000),   // rejected
    ]);
    let mappings = vec![mapping("CPAM93", Some("fund-93")), mapping("LOYER", None)];
    let groups = vec![
        group("grp-full", "fund-93", "2026-01-14", 100_000),
        group("grp-part", "fund-93", "2026-01-02", 50_000),
    ];
    let funds = vec![fund("fund-93", "93", "CPAM 93")];
    let repos = BankStatementReconciliationRepos {
        mappings: &mappings,
        groups: &groups,
        funds: &funds,
        open_procedures: no_open_procedures(),
        wires: &[],
    };

    let recon = compute_reconciliation(
        &parse_result,
        &repos,
        &[
            assign_groups("line-1", &["grp-part"]),
            acknowledge("line-1"),
            assign_groups("line-2", &[]),
            acknowledge("line-2"),
        ],
    )
    .unwrap();
    let recap = &recon.recap;
    assert_eq!(recap.lines_taken_count, 2);
    assert_eq!(
        recap.total_amount, 180_000,
        "the full amounts, remainder included"
    );
    assert_eq!(recap.partly_paid_lines.len(), 1);
    let partly = &recap.partly_paid_lines[0];
    assert_eq!(partly.line_id, "line-1");
    assert_eq!(partly.credit_line.amount, 80_000);
    assert_eq!(partly.covered_amount, 50_000);
    assert_eq!(partly.remainder_amount, 30_000);
    assert_eq!(partly.fund_id, "fund-93");
}

// #697 — the recap carries the statement's period, and its month when the
// period covers exactly one calendar month.
fn recap_with_period(period: Option<&str>) -> BankStatementRecap {
    let funds = vec![fund("fund-93", "93", "CPAM 93")];
    let repos = BankStatementReconciliationRepos {
        mappings: &[],
        groups: &[],
        funds: &funds,
        open_procedures: no_open_procedures(),
        wires: &[],
    };
    let mut parse_result = statement(vec![line_on("2026-10-10", "CPAM93", 1_000)]);
    parse_result.period = period.map(str::to_string);
    compute_reconciliation(&parse_result, &repos, &[])
        .unwrap()
        .recap
}

#[test]
fn test_recap_period_of_one_whole_month_names_the_month() {
    let october = recap_with_period(Some("du 01/10/2026 au 31/10/2026"));
    assert_eq!(october.period_start.as_deref(), Some("2026-10-01"));
    assert_eq!(october.period_end.as_deref(), Some("2026-10-31"));
    assert_eq!(october.period_month.as_deref(), Some("2026-10"));
}

#[test]
fn test_recap_period_across_two_months_has_dates_but_no_month() {
    let straddling = recap_with_period(Some("du 15/09/2026 au 14/10/2026"));
    assert_eq!(straddling.period_start.as_deref(), Some("2026-09-15"));
    assert_eq!(straddling.period_end.as_deref(), Some("2026-10-14"));
    assert_eq!(straddling.period_month, None);
}

#[test]
fn test_recap_period_of_a_leap_february_names_the_month() {
    let february = recap_with_period(Some("du 01/02/2028 au 29/02/2028"));
    assert_eq!(february.period_month.as_deref(), Some("2028-02"));
}

#[test]
fn test_recap_without_a_period_has_no_dates() {
    let unknown = recap_with_period(None);
    assert_eq!(unknown.period_start, None);
    assert_eq!(unknown.period_end, None);
    assert_eq!(unknown.period_month, None);
}
