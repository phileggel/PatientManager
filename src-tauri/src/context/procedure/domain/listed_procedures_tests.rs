use chrono::NaiveDate;

use super::*;
use crate::context::procedure::{PaymentMethod, ProcedureStatus};

fn procedure(id: &str, date: &str, status: ProcedureStatus) -> Procedure {
    Procedure::restore(
        id.to_string(),
        "patient-1".to_string(),
        None,
        "type-1".to_string(),
        NaiveDate::parse_from_str(date, "%Y-%m-%d").expect("a date"),
        50_000,
        PaymentMethod::None,
        None,
        None,
        None,
        status,
    )
}

fn overdue_ids(procedures: Vec<Procedure>) -> Vec<String> {
    listed(procedures)
        .into_iter()
        .filter(|line| line.is_overdue)
        .map(|line| line.procedure.id)
        .collect()
}

#[test]
fn pro_170_the_procedures_are_listed_by_date_and_keep_their_order_within_a_day() {
    let lines = listed(vec![
        procedure("march", "2026-03-01", ProcedureStatus::Created),
        procedure("z-first", "2026-01-15", ProcedureStatus::Created),
        procedure("a-second", "2026-01-15", ProcedureStatus::Created),
        procedure("last-year", "2025-12-31", ProcedureStatus::Created),
    ]);

    let ids: Vec<&str> = lines.iter().map(|l| l.procedure.id.as_str()).collect();
    assert_eq!(ids, ["last-year", "z-first", "a-second", "march"]);
}

#[test]
fn pro_310_a_created_procedure_strictly_before_the_mark_is_overdue() {
    let overdue = overdue_ids(vec![
        procedure("before", "2025-05-31", ProcedureStatus::Created),
        procedure("same-day", "2025-06-01", ProcedureStatus::Created),
        procedure("after", "2025-06-02", ProcedureStatus::Created),
        procedure(
            "reconciled-before",
            "2025-04-01",
            ProcedureStatus::Reconciled,
        ),
        procedure("mark", "2025-06-01", ProcedureStatus::FundPaid),
    ]);

    assert_eq!(overdue, ["before"]);
}

#[test]
fn pro_310_only_a_fund_reconciled_status_sets_the_mark() {
    let setting: Vec<ProcedureStatus> = ProcedureStatus::ALL
        .into_iter()
        .filter(|status| {
            let overdue = overdue_ids(vec![
                procedure("late", "2025-01-01", ProcedureStatus::Created),
                procedure("mark", "2025-06-01", *status),
            ]);
            overdue == ["late"]
        })
        .collect();

    assert_eq!(
        setting,
        [
            ProcedureStatus::Reconciled,
            ProcedureStatus::PartiallyReconciled,
            ProcedureStatus::FundPaid,
            ProcedureStatus::PartiallyFundPaid,
            ProcedureStatus::ImportFundPaid,
        ]
    );
}

#[test]
fn pro_310a_an_overdue_procedure_written_off_is_no_longer_overdue() {
    let today = NaiveDate::from_ymd_opt(2026, 1, 1).expect("a date");
    let late = procedure("late", "2025-01-01", ProcedureStatus::Created);
    let mark = procedure("mark", "2025-06-01", ProcedureStatus::FundPaid);
    assert_eq!(overdue_ids(vec![late.clone(), mark.clone()]), ["late"]);

    let written_off = late.write_off(today).expect("a write-off");

    assert!(overdue_ids(vec![written_off, mark]).is_empty());
}
