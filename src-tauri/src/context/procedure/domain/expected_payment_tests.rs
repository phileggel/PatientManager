use super::*;
use crate::context::procedure::{ProcedureError, ProcedureStatus, UnreconciledProcedure};

fn day(day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, day).expect("a real date")
}

fn recorded(
    status: ProcedureStatus,
    fund: Option<&str>,
    method: PaymentMethod,
    paid_on: Option<NaiveDate>,
    paid: Option<i64>,
) -> Procedure {
    Procedure::restore(
        "procedure-1".to_string(),
        "patient-1".to_string(),
        fund.map(str::to_string),
        "type-1".to_string(),
        day(14),
        60_000,
        method,
        None,
        paid_on,
        paid,
        status,
    )
}

fn awaiting(status: ProcedureStatus, paid: Option<i64>) -> Procedure {
    recorded(status, Some("fund-1"), PaymentMethod::None, None, paid)
}

#[test]
fn pro_221_a_fund_is_expected_unless_told_otherwise_fund_or_not() {
    let without_fund = recorded(
        ProcedureStatus::Created,
        None,
        PaymentMethod::None,
        None,
        None,
    );
    assert_eq!(
        without_fund.expected_payment_method(),
        ExpectedPaymentMethod::Fund
    );
    let by_card = without_fund.expecting(ExpectedPaymentMethod::BankCard);
    assert_eq!(
        by_card.expected_payment_method(),
        ExpectedPaymentMethod::BankCard
    );
}

/// A new method breaks the build here until `ALL`, which the queries read, holds it.
#[test]
fn all_holds_every_expected_payment_method() {
    use ExpectedPaymentMethod::{BankCard, Cash, Check, Fund};
    let places = ExpectedPaymentMethod::ALL.map(|method| match method {
        Fund => 0,
        Check => 1,
        BankCard => 2,
        Cash => 3,
    });
    assert_eq!(places, [0, 1, 2, 3]);
}

#[test]
fn every_expected_payment_method_is_read_back_as_stored() {
    for method in ExpectedPaymentMethod::ALL {
        assert_eq!(method.as_db_str().parse(), Ok(method));
    }
    let unknown: Result<ExpectedPaymentMethod, _> = "WIRE".parse();
    assert_eq!(unknown, Err("WIRE".to_string()));
}

#[test]
fn pro_253_pro_335_it_changes_while_nothing_is_recorded_or_an_import_awaits_an_amount() {
    for status in ProcedureStatus::ALL {
        for (paid, awaits) in [(None, true), (Some(40_000), true), (Some(60_000), false)] {
            let procedure = awaiting(status, paid);
            let expected = match status {
                ProcedureStatus::None | ProcedureStatus::Created => true,
                ProcedureStatus::ImportFundPaid | ProcedureStatus::ImportDirectlyPaid => awaits,
                _ => false,
            };
            assert_eq!(
                procedure.can_change_expected_payment_method(),
                expected,
                "{status:?}, {paid:?}"
            );
            assert_eq!(
                procedure.actions(false).can_change_expected_payment_method,
                expected
            );
        }
    }
}

#[test]
fn pro_253_an_edit_that_changes_it_on_a_procedure_an_import_paid_is_refused() {
    let paid = awaiting(ProcedureStatus::ImportFundPaid, Some(60_000));
    let sent = paid.clone().expecting(ExpectedPaymentMethod::Check);

    let refused = paid.edited_as(sent, false);

    assert!(
        matches!(
            refused,
            Err(ProcedureError::ExpectedPaymentMethodNotEditable)
        ),
        "{refused:?}"
    );
}

#[test]
fn pro_253_it_is_judged_on_what_is_recorded_not_on_the_edit() {
    // Billed more by the same edit, it would await an amount.
    let paid = awaiting(ProcedureStatus::ImportFundPaid, Some(60_000));
    let mut sent = paid.clone().expecting(ExpectedPaymentMethod::Check);
    sent.billed_amount = 80_000;

    assert!(paid.edited_as(sent, false).is_err());
}

#[test]
fn pro_334_a_recorded_payment_is_read_with_its_date_the_expected_one_without() {
    use ReadPaymentMethod::{BankCard, BankTransfer, Cash, Check, Fund};
    let paid = |fund, method| {
        recorded(
            ProcedureStatus::ImportDirectlyPaid,
            fund,
            method,
            Some(day(20)),
            Some(60_000),
        )
        .expecting(ExpectedPaymentMethod::Check)
        .read_payment()
    };
    for (fund, method, read) in [
        (Some("fund-1"), PaymentMethod::Cash, Cash),
        (Some("fund-1"), PaymentMethod::Check, Check),
        (None, PaymentMethod::BankCard, BankCard),
        (Some("fund-1"), PaymentMethod::BankTransfer, Fund),
        (None, PaymentMethod::BankTransfer, BankTransfer),
    ] {
        let date = Some(day(20));
        assert_eq!(paid(fund, method), ReadPayment { method: read, date });
    }

    for (expected, read) in [
        (ExpectedPaymentMethod::Fund, Fund),
        (ExpectedPaymentMethod::Check, Check),
        (ExpectedPaymentMethod::BankCard, BankCard),
        (ExpectedPaymentMethod::Cash, Cash),
    ] {
        let to_be_paid = awaiting(ProcedureStatus::Created, None).expecting(expected);
        let date = None;
        assert_eq!(
            to_be_paid.read_payment(),
            ReadPayment { method: read, date }
        );
    }
}

#[test]
fn pro_334_a_method_with_no_amount_received_or_an_amount_with_no_method_reads_the_expected_one() {
    let nothing_received = recorded(
        ProcedureStatus::Created,
        Some("fund-1"),
        PaymentMethod::Check,
        Some(day(20)),
        None,
    );
    let announced = awaiting(ProcedureStatus::Reconciled, Some(60_000));
    for procedure in [nothing_received, announced] {
        let expected = ReadPayment {
            method: ReadPaymentMethod::Fund,
            date: None,
        };
        assert_eq!(procedure.read_payment(), expected);
    }
}

#[test]
fn fpm_100_a_manual_fund_payment_takes_a_created_procedure_a_fund_is_to_pay() {
    use ExpectedPaymentMethod::{BankCard, Cash, Check, Fund};
    for status in ProcedureStatus::ALL {
        for method in [Fund, Check, BankCard, Cash] {
            assert_eq!(
                awaiting(status, None)
                    .expecting(method)
                    .may_join_fund_payment(),
                status == ProcedureStatus::Created && method == Fund,
                "{status:?}, {method:?}"
            );
        }
    }
}

#[test]
fn fpa_500_the_report_names_what_a_fund_is_to_pay_and_is_not_written_off() {
    for (expected_payment_method, written_off, is_reported) in [
        (ExpectedPaymentMethod::Fund, false, true),
        (ExpectedPaymentMethod::Fund, true, false),
        (ExpectedPaymentMethod::Check, false, false),
        (ExpectedPaymentMethod::Check, true, false),
    ] {
        let procedure = UnreconciledProcedure {
            procedure_id: "procedure-1".to_string(),
            patient_name: None,
            patient_ssn: None,
            procedure_date: day(14),
            fund_id: None,
            amount: Some(60_000),
            written_off,
            expected_payment_method,
        };
        assert_eq!(
            procedure.is_reported(),
            is_reported,
            "{expected_payment_method:?}, written off: {written_off}"
        );
    }
}

#[test]
fn bsm_074_a_created_one_waits_for_a_check_a_card_or_cash_only() {
    use ExpectedPaymentMethod::{BankCard, Cash, Check, Fund};
    for (method, expected) in [(Check, true), (BankCard, true), (Cash, true), (Fund, false)] {
        let procedure = awaiting(ProcedureStatus::Created, None).expecting(method);
        assert_eq!(procedure.awaits_direct_payment(), expected, "{method:?}");
    }
}

#[test]
fn bsm_074_one_imported_and_paid_in_part_does_not_wait() {
    let paid_in_part = awaiting(ProcedureStatus::ImportDirectlyPaid, Some(20_000))
        .expecting(ExpectedPaymentMethod::Check);
    assert!(!paid_in_part.awaits_direct_payment());
}

#[test]
fn bsm_074_nothing_billed_nothing_waits() {
    let mut free = awaiting(ProcedureStatus::Created, None).expecting(ExpectedPaymentMethod::Check);
    free.billed_amount = 0;
    assert!(!free.awaits_direct_payment());
}

#[test]
fn bsm_074_a_written_off_one_does_not_wait() -> Result<(), ProcedureError> {
    let lost = awaiting(ProcedureStatus::Created, None)
        .expecting(ExpectedPaymentMethod::Check)
        .write_off(day(20))?;
    assert!(!lost.awaits_direct_payment());
    Ok(())
}
