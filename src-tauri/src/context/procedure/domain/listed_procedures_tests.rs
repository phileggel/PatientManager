use std::collections::HashSet;

use chrono::NaiveDate;

use super::*;
use crate::context::procedure::{ExpectedPaymentMethod, PaymentMethod, ProcedureStatus};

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
    listed(procedures, &HashSet::new())
        .into_iter()
        .filter(|line| line.is_overdue)
        .map(|line| line.procedure.id)
        .collect()
}

#[test]
fn pro_170_the_procedures_are_listed_by_date_and_keep_their_order_within_a_day() {
    let procedures = vec![
        procedure("march", "2026-03-01", ProcedureStatus::Created),
        procedure("z-first", "2026-01-15", ProcedureStatus::Created),
        procedure("a-second", "2026-01-15", ProcedureStatus::Created),
        procedure("last-year", "2025-12-31", ProcedureStatus::Created),
    ];

    let lines = listed(procedures, &HashSet::new());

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
fn pro_s22_one_to_be_paid_by_cheque_card_or_cash_is_never_overdue() {
    let waiting =
        |id, method| procedure(id, "2026-06-02", ProcedureStatus::Created).expecting(method);

    let overdue = overdue_ids(vec![
        waiting("cheque", ExpectedPaymentMethod::Check),
        waiting("card", ExpectedPaymentMethod::BankCard),
        waiting("cash", ExpectedPaymentMethod::Cash),
        waiting("fund", ExpectedPaymentMethod::Fund),
        procedure("mark", "2026-07-01", ProcedureStatus::FundPaid),
    ]);

    assert_eq!(overdue, ["fund"]);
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

/// The statuses for which `may` holds of a procedure billed `billed`, nothing received.
fn statuses_where(billed: i64, may: fn(ProcedureActions) -> bool) -> Vec<ProcedureStatus> {
    ProcedureStatus::ALL
        .into_iter()
        .filter(|status| {
            let mut procedure = procedure("p", "2026-01-01", *status);
            procedure.billed_amount = billed;
            may(procedure.actions(false))
        })
        .collect()
}

#[test]
fn pro_190_pro_030a_only_a_status_free_of_any_payment_is_edited_or_deleted() {
    let free = [
        ProcedureStatus::None,
        ProcedureStatus::Created,
        ProcedureStatus::ImportDirectlyPaid,
        ProcedureStatus::ImportFundPaid,
    ];

    let mut editable = statuses_where(50_000, |actions| actions.can_edit);
    let mut deletable = statuses_where(50_000, |actions| actions.can_delete);

    let by_name = |status: &ProcedureStatus| format!("{status:?}");
    editable.sort_by_key(by_name);
    deletable.sort_by_key(by_name);
    let mut expected = free.to_vec();
    expected.sort_by_key(by_name);
    assert_eq!(editable, expected);
    assert_eq!(deletable, expected);
}

#[test]
fn ref_010_a_procedure_a_fund_paid_may_be_refunded_a_negative_line_never() {
    assert_eq!(
        statuses_where(50_000, |actions| actions.can_refund),
        [
            ProcedureStatus::FundPaid,
            ProcedureStatus::PartiallyFundPaid,
            ProcedureStatus::ImportFundPaid,
        ]
    );
    assert!(statuses_where(-50_000, |actions| actions.can_refund).is_empty());
}

#[test]
fn ref_250_a_negative_line_of_a_fund_payment_may_be_linked_a_positive_one_never() {
    assert_eq!(
        statuses_where(-50_000, |actions| actions.can_link),
        [
            ProcedureStatus::Reconciled,
            ProcedureStatus::PartiallyReconciled,
            ProcedureStatus::FundPaid,
            ProcedureStatus::PartiallyFundPaid,
        ]
    );
    assert!(statuses_where(50_000, |actions| actions.can_link).is_empty());
}

#[test]
fn pro_340_only_an_unpaid_status_may_be_written_off() {
    assert_eq!(
        statuses_where(50_000, |actions| actions.can_write_off),
        [
            ProcedureStatus::None,
            ProcedureStatus::Created,
            ProcedureStatus::PartiallyReconciled,
            ProcedureStatus::PartiallyFundPaid,
            ProcedureStatus::ImportDirectlyPaid,
            ProcedureStatus::ImportFundPaid,
        ]
    );
}

#[test]
fn pro_340_what_awaits_an_amount_may_be_written_off_once() {
    let today = NaiveDate::from_ymd_opt(2026, 2, 1).expect("a date");
    let awaiting = procedure("p", "2026-01-01", ProcedureStatus::Created);
    let mut received = awaiting.clone();
    received.paid_amount = Some(50_000);
    let reconciled = procedure("r", "2026-01-01", ProcedureStatus::Reconciled);
    assert!(awaiting.actions(false).can_write_off);
    assert!(!received.actions(false).can_write_off);
    assert!(!reconciled.actions(false).can_write_off);

    let written_off = awaiting.write_off(today).expect("a write-off");

    assert!(!written_off.actions(false).can_write_off);
}

#[test]
fn pro_331_pro_332_a_line_says_what_is_awaited_and_from_whom() {
    let mut of_fund = procedure("p", "2026-01-01", ProcedureStatus::PartiallyFundPaid);
    of_fund.fund_id = Some("fund-1".to_string());
    of_fund.paid_amount = Some(20_000);

    let lines = listed(vec![of_fund], &HashSet::new());

    assert_eq!(lines[0].awaited_amount, 30_000);
    assert_eq!(
        lines[0].awaited_from,
        AwaitedFrom::Fund {
            fund_id: "fund-1".to_string()
        }
    );
}

#[test]
fn pro_361_one_paid_by_its_own_cash_payment_is_edited_and_deleted_as_a_created_one() {
    let procedures = vec![
        procedure("own", "2026-01-01", ProcedureStatus::DirectlyPaid),
        procedure("shared", "2026-01-02", ProcedureStatus::DirectlyPaid),
    ];

    let lines = listed(procedures, &HashSet::from(["own".to_string()]));

    let offered: Vec<_> = (lines.iter())
        .map(|line| {
            let actions = line.actions;
            (
                line.is_paid_by_own_cash,
                actions.can_edit,
                actions.can_delete,
                actions.can_change_expected_payment_method,
            )
        })
        .collect();
    assert_eq!(
        offered,
        [(true, true, true, true), (false, false, false, false)]
    );
}
