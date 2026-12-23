use chrono::NaiveDate;

use super::ProcedureStatus::{self, Overpaid, OverpaymentRefund};
use super::{is_fully_paid, PaymentMethod};

fn paid_on() -> NaiveDate {
    NaiveDate::from_ymd_opt(2024, 1, 1).unwrap()
}

fn those(hold: fn(ProcedureStatus) -> bool) -> Vec<ProcedureStatus> {
    ProcedureStatus::ALL
        .into_iter()
        .filter(|status| hold(*status))
        .collect()
}

/// REF-257
#[test]
fn only_the_two_sides_of_a_refund_hold_their_group() {
    assert_eq!(
        those(ProcedureStatus::holds_its_group),
        [Overpaid, OverpaymentRefund]
    );
}

#[test]
fn payment_method_no_date_returns_none() {
    assert_eq!(
        PaymentMethod::from_payment(Some("ES"), None),
        PaymentMethod::None
    );
}

#[test]
fn payment_method_es_returns_cash() {
    assert_eq!(
        PaymentMethod::from_payment(Some("ES"), Some(paid_on())),
        PaymentMethod::Cash
    );
}

#[test]
fn payment_method_ch_returns_check() {
    assert_eq!(
        PaymentMethod::from_payment(Some("CH"), Some(paid_on())),
        PaymentMethod::Check
    );
}

#[test]
fn payment_method_other_infers_bank_transfer() {
    assert_eq!(
        PaymentMethod::from_payment(Some("VIR"), Some(paid_on())),
        PaymentMethod::BankTransfer
    );
}

#[test]
fn status_no_payment_returns_created() {
    assert_eq!(
        ProcedureStatus::from_payment(100_000, None, None, None, None),
        ProcedureStatus::Created
    );
}

#[test]
fn status_paid_es_no_fund_returns_import_directly_paid() {
    assert_eq!(
        ProcedureStatus::from_payment(
            100_000,
            Some(100_000),
            Some(paid_on()),
            Some("ES"),
            Some("fund-1")
        ),
        ProcedureStatus::ImportDirectlyPaid
    );
}

#[test]
fn status_paid_no_fund_returns_import_directly_paid() {
    assert_eq!(
        ProcedureStatus::from_payment(100_000, Some(100_000), Some(paid_on()), Some("VIR"), None),
        ProcedureStatus::ImportDirectlyPaid
    );
}

#[test]
fn status_paid_with_fund_returns_import_fund_paid() {
    assert_eq!(
        ProcedureStatus::from_payment(
            100_000,
            Some(100_000),
            Some(paid_on()),
            Some("VIR"),
            Some("fund-1")
        ),
        ProcedureStatus::ImportFundPaid
    );
}

#[test]
fn status_date_present_zero_paid_returns_created() {
    assert_eq!(
        ProcedureStatus::from_payment(
            100_000,
            Some(0),
            Some(paid_on()),
            Some("VIR"),
            Some("fund-1")
        ),
        ProcedureStatus::Created
    );
}

#[test]
fn is_fully_paid_true_when_paid_equals_required() {
    assert!(is_fully_paid(100_000, Some(100_000)));
}

#[test]
fn is_fully_paid_true_when_paid_exceeds_required() {
    assert!(is_fully_paid(100_000, Some(110_000)));
}

#[test]
fn is_fully_paid_false_when_paid_less_than_required() {
    assert!(!is_fully_paid(100_000, Some(50_000)));
}

#[test]
fn is_fully_paid_false_when_required_is_zero() {
    assert!(!is_fully_paid(0, Some(0)));
    assert!(!is_fully_paid(0, Some(100_000)));
}

#[test]
fn is_fully_paid_false_when_paid_is_none() {
    assert!(!is_fully_paid(100_000, None));
}
