use chrono::NaiveDate;

use super::*;
use crate::context::procedure::domain::procedure_edit::EditedProcedure;

fn day(day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, day).expect("a real date")
}

fn created(expected: ExpectedPaymentMethod, billed_amount: i64) -> Procedure {
    Procedure::restore(
        "procedure-1".to_string(),
        "patient-1".to_string(),
        Some("fund-1".to_string()),
        "type-1".to_string(),
        day(14),
        billed_amount,
        PaymentMethod::None,
        None,
        None,
        None,
        ProcedureStatus::Created,
    )
    .expecting(expected)
}

/// Paid in cash on `paid_on`, its own payment; a fund was to pay it.
fn paid_on(paid_on: NaiveDate) -> Procedure {
    created(ExpectedPaymentMethod::Fund, 45_000)
        .pay_directly(PaymentMethod::Cash, paid_on)
        .expect("it was created")
}

/// What the form sends for `recorded` opened and saved with `expected`.
fn sent(recorded: &Procedure, expected: ExpectedPaymentMethod) -> Procedure {
    recorded.clone().expecting(expected)
}

fn edit_own(recorded: &Procedure, sent: Procedure) -> EditedProcedure {
    recorded.edited_as(sent, true).expect("an accepted edit")
}

fn payment_of(procedure: &Procedure) -> (ProcedureStatus, PaymentMethod, Option<NaiveDate>, i64) {
    (
        procedure.payment_status,
        procedure.payment_method,
        procedure.confirmed_payment_date,
        procedure.amount_paid(),
    )
}

const UNPAID: (ProcedureStatus, PaymentMethod, Option<NaiveDate>, i64) =
    (ProcedureStatus::Created, PaymentMethod::None, None, 0);

#[test]
fn pro_360_one_expected_in_cash_is_paid_on_its_date_for_its_amount() {
    let (paid, change) = created(ExpectedPaymentMethod::Cash, 45_000)
        .paid_in_expected_cash()
        .unwrap();

    let expected = (
        ProcedureStatus::DirectlyPaid,
        PaymentMethod::Cash,
        Some(day(14)),
        45_000,
    );
    assert_eq!(payment_of(&paid), expected);
    assert_eq!(change, OwnCashPaymentChange::Recorded);
}

#[test]
fn pro_360a_nothing_is_paid_for_no_amount_or_another_method() {
    for (method, amount) in [
        (ExpectedPaymentMethod::Cash, 0),
        (ExpectedPaymentMethod::Cash, -45_000),
        (ExpectedPaymentMethod::Fund, 45_000),
        (ExpectedPaymentMethod::Check, 45_000),
        (ExpectedPaymentMethod::BankCard, 45_000),
    ] {
        let procedure = created(method, amount);
        let left = procedure.clone().paid_in_expected_cash().unwrap();
        assert_eq!(left, (procedure, OwnCashPaymentChange::Kept), "{method:?}");
    }
}

#[test]
fn pro_362_the_payment_follows_the_amount_and_the_date_it_was_on() {
    let recorded = paid_on(day(14));
    let mut corrected = sent(&recorded, ExpectedPaymentMethod::Cash);
    corrected.billed_amount = 54_000;
    corrected.procedure_date = day(15);

    let edit = edit_own(&recorded, corrected);

    let expected = (
        ProcedureStatus::DirectlyPaid,
        PaymentMethod::Cash,
        Some(day(15)),
        54_000,
    );
    assert_eq!(payment_of(&edit.procedure), expected);
    assert_eq!(edit.cash_payment, OwnCashPaymentChange::Corrected);
}

#[test]
fn pro_362a_a_payment_of_another_day_keeps_its_date() {
    let recorded = paid_on(day(20));
    let mut moved = sent(&recorded, ExpectedPaymentMethod::Cash);
    moved.procedure_date = day(11);

    let edit = edit_own(&recorded, moved);

    assert_eq!(edit.procedure.procedure_date, day(11));
    assert_eq!(edit.procedure.confirmed_payment_date, Some(day(20)));
}

#[test]
fn pro_363_saved_as_paid_in_cash_nothing_changes_whatever_was_expected() {
    let recorded = paid_on(day(14));

    let edit = edit_own(&recorded, sent(&recorded, ExpectedPaymentMethod::Cash));

    assert!(edit.is_unchanged);
    assert_eq!(edit.cash_payment, OwnCashPaymentChange::Kept);
}

#[test]
fn pro_368_another_type_is_written_and_leaves_the_payment_as_it_is() {
    let recorded = paid_on(day(14));
    let mut retyped = sent(&recorded, ExpectedPaymentMethod::Cash);
    retyped.procedure_type_id = "type-2".to_string();

    let edit = edit_own(&recorded, retyped);

    assert!(!edit.is_unchanged);
    assert_eq!(edit.cash_payment, OwnCashPaymentChange::Kept);
    assert_eq!(edit.procedure.procedure_type_id, "type-2");
}

#[test]
fn pro_364_another_method_or_no_amount_removes_the_payment() {
    let recorded = paid_on(day(14));
    let mut free = sent(&recorded, ExpectedPaymentMethod::Cash);
    free.billed_amount = 0;
    for edited in [
        sent(&recorded, ExpectedPaymentMethod::Fund),
        sent(&recorded, ExpectedPaymentMethod::Check),
        sent(&recorded, ExpectedPaymentMethod::BankCard),
        free,
    ] {
        let method = edited.expected_payment_method();
        let edit = edit_own(&recorded, edited);
        assert_eq!(payment_of(&edit.procedure), UNPAID, "{method:?}");
        assert_eq!(edit.cash_payment, OwnCashPaymentChange::Removed);
        assert_eq!(edit.procedure.expected_payment_method(), method);
        assert!(!edit.is_unchanged, "{method:?}");
    }
}

#[test]
fn pro_365_a_created_one_left_in_cash_is_paid_even_by_an_edit_that_changes_nothing() {
    let recorded = created(ExpectedPaymentMethod::Cash, 45_000);

    let edit = recorded.edited_as(recorded.clone(), false).unwrap();

    assert!(!edit.is_unchanged);
    assert_eq!(edit.cash_payment, OwnCashPaymentChange::Recorded);
    assert_eq!(edit.procedure.confirmed_payment_date, Some(day(14)));
}

#[test]
fn pro_365_pro_343_a_written_off_one_paid_in_cash_is_no_longer_lost() {
    let recorded = created(ExpectedPaymentMethod::Fund, 45_000)
        .write_off(day(30))
        .unwrap();
    let in_cash = sent(&recorded, ExpectedPaymentMethod::Cash);

    let edit = recorded.edited_as(in_cash, false).unwrap();

    assert_eq!(edit.procedure.written_off_on(), None);
}

#[test]
fn pro_365a_cash_chosen_for_the_rest_of_an_imported_one_records_no_payment() {
    let imported = Procedure::restore(
        "procedure-1".to_string(),
        "patient-1".to_string(),
        Some("fund-1".to_string()),
        "type-1".to_string(),
        day(14),
        50_000,
        PaymentMethod::BankTransfer,
        None,
        Some(day(20)),
        Some(30_000),
        ProcedureStatus::ImportFundPaid,
    );

    let in_cash = sent(&imported, ExpectedPaymentMethod::Cash);
    let edit = imported.edited_as(in_cash, false).unwrap();

    assert_eq!(edit.cash_payment, OwnCashPaymentChange::Kept);
    assert_eq!(payment_of(&edit.procedure), payment_of(&imported));
    assert_eq!(edit.procedure.awaited_amount(), 20_000);
}

#[test]
fn pro_366_a_paid_one_is_deleted_only_when_the_cash_payment_is_its_own() {
    let recorded = paid_on(day(14));
    assert!(recorded.ensure_deletable(true).is_ok());
    assert!(recorded.ensure_deletable(false).is_err());
}
