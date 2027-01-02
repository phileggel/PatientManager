use super::*;

#[test]
fn is_blocking_matches_the_seven_blocking_lifecycle_statuses() {
    let blocking = [
        ProcedureStatus::Reconciled,
        ProcedureStatus::PartiallyReconciled,
        ProcedureStatus::FundPaid,
        ProcedureStatus::PartiallyFundPaid,
        ProcedureStatus::DirectlyPaid,
        ProcedureStatus::Overpaid,
        ProcedureStatus::OverpaymentRefund,
    ];
    for status in blocking {
        assert!(
            status.is_blocking(),
            "{status:?} must be classified as blocking"
        );
    }
}

/// No wildcard arm on purpose: a status added to the enum stops compiling here.
/// Add it to `ALL` in the same edit — this match is the reminder, not the proof:
/// nothing can iterate a status that `ALL` does not list.
fn is_listed(status: ProcedureStatus) -> bool {
    match status {
        ProcedureStatus::None
        | ProcedureStatus::Created
        | ProcedureStatus::Reconciled
        | ProcedureStatus::PartiallyReconciled
        | ProcedureStatus::DirectlyPaid
        | ProcedureStatus::FundPaid
        | ProcedureStatus::PartiallyFundPaid
        | ProcedureStatus::ImportDirectlyPaid
        | ProcedureStatus::ImportFundPaid
        | ProcedureStatus::Overpaid
        | ProcedureStatus::OverpaymentRefund => ProcedureStatus::ALL.contains(&status),
    }
}

#[test]
fn debt_031_all_lists_every_status_once() {
    let stored: std::collections::HashSet<&str> =
        ProcedureStatus::ALL.iter().map(|s| s.as_db_str()).collect();
    assert_eq!(
        stored.len(),
        ProcedureStatus::ALL.len(),
        "a status is listed twice"
    );
    for status in ProcedureStatus::ALL {
        assert!(is_listed(status));
        assert_eq!(status.as_db_str().parse::<ProcedureStatus>(), Ok(status));
    }
}

#[test]
fn debt_031_blocking_lists_the_seven_blocking_statuses() {
    let blocking: Vec<ProcedureStatus> = ProcedureStatus::blocking().collect();
    assert_eq!(
        blocking,
        [
            ProcedureStatus::Reconciled,
            ProcedureStatus::PartiallyReconciled,
            ProcedureStatus::DirectlyPaid,
            ProcedureStatus::FundPaid,
            ProcedureStatus::PartiallyFundPaid,
            ProcedureStatus::Overpaid,
            ProcedureStatus::OverpaymentRefund,
        ]
    );
}

#[test]
fn is_blocking_excludes_initial_created_and_import_statuses() {
    let non_blocking = [
        ProcedureStatus::None,
        ProcedureStatus::Created,
        ProcedureStatus::ImportDirectlyPaid,
        ProcedureStatus::ImportFundPaid,
    ];
    for status in non_blocking {
        assert!(
            !status.is_blocking(),
            "{status:?} must NOT be classified as blocking"
        );
    }
}

#[test]
fn procedure_status_db_codec_round_trips_every_variant() {
    // Listing every variant explicitly so a future `ProcedureStatus`
    // addition fails to compile here until the codec is extended.
    let variants = [
        ProcedureStatus::None,
        ProcedureStatus::Created,
        ProcedureStatus::Reconciled,
        ProcedureStatus::PartiallyReconciled,
        ProcedureStatus::DirectlyPaid,
        ProcedureStatus::FundPaid,
        ProcedureStatus::PartiallyFundPaid,
        ProcedureStatus::ImportDirectlyPaid,
        ProcedureStatus::ImportFundPaid,
        ProcedureStatus::Overpaid,
        ProcedureStatus::OverpaymentRefund,
    ];
    for v in variants {
        let s = v.as_db_str();
        let parsed: ProcedureStatus = s
            .parse()
            .unwrap_or_else(|e| panic!("round-trip failed for {v:?}: {e}"));
        assert_eq!(v, parsed, "{v:?} did not round-trip via {s:?}");
    }
}

#[test]
fn procedure_status_from_str_unknown_returns_err_with_input() {
    let err = "WAT".parse::<ProcedureStatus>().unwrap_err();
    assert_eq!(err, "WAT");
}

#[test]
fn payment_method_db_codec_round_trips_non_none_variants() {
    // None ↔ SQL NULL, not a string — covered by the as_db_str = None
    // assertion below.
    for v in [
        PaymentMethod::Cash,
        PaymentMethod::Check,
        PaymentMethod::BankCard,
        PaymentMethod::BankTransfer,
    ] {
        let s = v
            .as_db_str()
            .unwrap_or_else(|| panic!("non-None variant {v:?} must serialize"));
        let parsed: PaymentMethod = s
            .parse()
            .unwrap_or_else(|e| panic!("round-trip failed for {v:?}: {e}"));
        assert_eq!(v, parsed);
    }
    assert_eq!(PaymentMethod::None.as_db_str(), None);
}

#[test]
fn payment_method_from_str_unknown_returns_err_with_input() {
    let err = "WAT".parse::<PaymentMethod>().unwrap_err();
    assert_eq!(err, "WAT");
}

fn make_new(patient_id: &str, procedure_type_id: &str) -> anyhow::Result<Procedure> {
    Procedure::new(
        patient_id.to_string(),
        None,
        procedure_type_id.to_string(),
        NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
        100_000,
        PaymentMethod::None,
        None,
        None,
        None,
        ProcedureStatus::Created,
    )
    .map_err(Into::into)
}

#[test]
fn test_640_bsm_039_pay_directly_takes_a_created_procedure_only() {
    let date = NaiveDate::from_ymd_opt(2026, 3, 10).unwrap();
    let paid = make_new("p", "t")
        .unwrap()
        .pay_directly(PaymentMethod::Check, date)
        .expect("a created procedure");
    assert_eq!(paid.payment_status, ProcedureStatus::DirectlyPaid);
    assert_eq!(paid.confirmed_payment_date, Some(date));
    assert_eq!(paid.paid_amount, Some(100_000));

    let reverted = paid.clone().revert_direct_payment();
    assert_eq!(reverted.payment_status, ProcedureStatus::Created);
    assert_eq!(reverted.paid_amount, None);

    let id = paid.id.clone();
    assert!(matches!(
        paid.pay_directly(PaymentMethod::Check, date),
        Err(ProcedureError::ProcedureStatusNotCreated { procedure_id }) if procedure_id == id
    ));
}

#[test]
fn test_602_r7_bsm_037a_a_group_settles_reconciled_procedures_only() {
    let date = NaiveDate::from_ymd_opt(2026, 3, 20).unwrap();
    let with = |status: ProcedureStatus| {
        let mut p = make_new("p", "t").unwrap();
        p.payment_status = status;
        p.paid_amount = Some(80_000);
        p
    };

    let full = with(ProcedureStatus::Reconciled)
        .settle_by_fund_group(date)
        .expect("reconciled");
    let partial = with(ProcedureStatus::PartiallyReconciled)
        .settle_by_fund_group(date)
        .expect("partially reconciled");

    assert_eq!(full.payment_status, ProcedureStatus::FundPaid);
    assert_eq!(full.payment_method, PaymentMethod::BankTransfer);
    assert_eq!(full.confirmed_payment_date, Some(date));
    assert_eq!(full.paid_amount, Some(80_000), "the paid amount is kept");
    assert_eq!(partial.payment_status, ProcedureStatus::PartiallyFundPaid);
    let overpaid = with(ProcedureStatus::Overpaid)
        .settle_by_fund_group(date)
        .expect("an overpaid procedure is kept");
    assert_eq!(overpaid.payment_status, ProcedureStatus::Overpaid);
    assert_eq!(overpaid.confirmed_payment_date, None, "left as it is");
    for refused in [
        ProcedureStatus::Created,
        ProcedureStatus::DirectlyPaid,
        ProcedureStatus::FundPaid,
    ] {
        assert!(
            matches!(
                with(refused).settle_by_fund_group(date),
                Err(ProcedureError::ProcedureStatusNotReconciled { .. })
            ),
            "{refused:?}"
        );
    }
}

#[test]
fn test_712_bsm_051_settle_by_fund_wire_takes_a_created_procedure_only() {
    let date = NaiveDate::from_ymd_opt(2026, 3, 20).unwrap();
    let settled = make_new("p", "t")
        .unwrap()
        .settle_by_fund_wire(date)
        .expect("a created procedure");
    assert_eq!(settled.payment_status, ProcedureStatus::FundPaid);
    assert_eq!(settled.payment_method, PaymentMethod::BankTransfer);
    assert_eq!(settled.confirmed_payment_date, Some(date));
    assert_eq!(settled.fund_reconciliation_date, Some(date));
    assert_eq!(settled.paid_amount, Some(100_000));

    let id = settled.id.clone();
    assert!(matches!(
        settled.settle_by_fund_wire(date),
        Err(ProcedureError::ProcedureStatusNotCreated { procedure_id }) if procedure_id == id
    ));
}

fn written_off_on() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, 12).unwrap()
}

fn with_status(status: ProcedureStatus, paid_amount: Option<i64>) -> Procedure {
    let mut p = make_new("p", "t").unwrap();
    p.payment_status = status;
    p.paid_amount = paid_amount;
    p
}

#[test]
fn pro_340_a_write_off_is_dated_and_changes_nothing_else() {
    let before = with_status(ProcedureStatus::PartiallyFundPaid, Some(55_000));

    let written_off = before
        .clone()
        .write_off(written_off_on())
        .expect("awaits 45,00 €");

    assert_eq!(written_off.written_off_on(), Some(written_off_on()));
    assert_eq!(
        written_off.clone().undo_write_off().expect("written off"),
        before,
        "PRO-341: status, amounts and fields as before"
    );
    assert!(!written_off.is_unpaid(), "PRO-330: no longer unpaid");
    assert_eq!(written_off.awaited_amount(), 45_000, "PRO-331 unchanged");
}

#[test]
fn pro_340a_a_write_off_is_refused_when_written_off_or_awaiting_nothing() {
    let written_off = with_status(ProcedureStatus::Created, None)
        .write_off(written_off_on())
        .expect("awaits its billed amount");
    assert!(matches!(
        written_off.write_off(written_off_on()),
        Err(ProcedureError::ProcedureAlreadyWrittenOff { .. })
    ));
    for (status, paid) in [
        (ProcedureStatus::FundPaid, Some(100_000)),
        (ProcedureStatus::DirectlyPaid, Some(100_000)),
        (ProcedureStatus::Reconciled, Some(60_000)),
        (ProcedureStatus::Created, Some(100_000)),
        (ProcedureStatus::ImportFundPaid, Some(100_000)),
        (ProcedureStatus::ImportDirectlyPaid, Some(100_000)),
    ] {
        assert!(
            matches!(
                with_status(status, paid).write_off(written_off_on()),
                Err(ProcedureError::ProcedureAwaitsNothing { .. })
            ),
            "{status:?} {paid:?}"
        );
    }
}

#[test]
fn pro_341a_an_undo_is_refused_when_not_written_off() {
    assert!(matches!(
        with_status(ProcedureStatus::Created, None).undo_write_off(),
        Err(ProcedureError::ProcedureNotWrittenOff { .. })
    ));
}

#[test]
fn pro_342b_343_342ba_343b_an_edit_keeps_the_stored_write_off_while_it_holds() {
    let stored = with_status(ProcedureStatus::Created, None)
        .write_off(written_off_on())
        .expect("awaits its billed amount");
    let edited = |status, paid| {
        Procedure::with_id(
            stored.id.clone(),
            "p".to_string(),
            None,
            "t".to_string(),
            stored.procedure_date,
            stored.billed_amount,
            PaymentMethod::None,
            None,
            None,
            paid,
            status,
        )
        .unwrap()
    };

    let still_unpaid = edited(ProcedureStatus::Created, Some(40_000)).carry_write_off_of(&stored);
    // PRO-342Ba: only its date edited.
    let mut redated = stored.clone();
    redated.procedure_date = stored.procedure_date - chrono::Duration::days(3);
    let redated = redated.carry_write_off_of(&stored);
    let paid = edited(ProcedureStatus::DirectlyPaid, Some(100_000)).carry_write_off_of(&stored);
    let never = edited(ProcedureStatus::Created, None)
        .carry_write_off_of(&with_status(ProcedureStatus::Created, None));

    let mut amount_to_zero = edited(ProcedureStatus::Created, None);
    amount_to_zero.billed_amount = 0;
    let amount_to_zero = amount_to_zero.carry_write_off_of(&stored);

    assert_eq!(
        still_unpaid.written_off_on(),
        Some(written_off_on()),
        "PRO-342B"
    );
    assert_eq!(
        redated.written_off_on(),
        Some(written_off_on()),
        "PRO-342Ba"
    );
    assert_eq!(paid.written_off_on(), None, "PRO-343: it no longer holds");
    assert_eq!(amount_to_zero.written_off_on(), None, "PRO-343b");
    assert_eq!(never.written_off_on(), None, "an edit never takes one");
}

#[test]
fn pro_s3_an_edited_import_keeps_its_write_off_while_an_amount_is_awaited() {
    let mut import = with_status(ProcedureStatus::ImportFundPaid, Some(30_000));
    import.billed_amount = 50_000;
    let stored = import
        .clone()
        .write_off(written_off_on())
        .expect("awaits 20,00 €");
    let billed_at = |billed_amount| Procedure {
        billed_amount,
        ..import.clone()
    };

    let raised = billed_at(60_000).carry_write_off_of(&stored);
    let settled = billed_at(30_000).carry_write_off_of(&stored);

    assert_eq!(raised.written_off_on(), Some(written_off_on()));
    assert_eq!(settled.written_off_on(), None);
}

fn reasons_of(err: ProcedureError) -> Vec<ProcedureInvalidReason> {
    match err {
        ProcedureError::ProcedureInvalid { reasons } => reasons,
        other => panic!("expected ProcedureInvalid, got {other:?}"),
    }
}

#[test]
fn new_rejects_empty_patient_id() {
    let err = make_new("   ", "pt-1").unwrap_err();
    let err = err.downcast::<ProcedureError>().unwrap();
    assert_eq!(
        reasons_of(err),
        vec![ProcedureInvalidReason::PatientIdEmpty]
    );
}

#[test]
fn new_rejects_empty_procedure_type_id() {
    let err = make_new("patient-1", "").unwrap_err();
    let err = err.downcast::<ProcedureError>().unwrap();
    assert_eq!(
        reasons_of(err),
        vec![ProcedureInvalidReason::ProcedureTypeIdEmpty]
    );
}

#[test]
fn pro_125_new_answers_both_missing_references_at_once() {
    let err = make_new("", " ").unwrap_err();
    let err = err.downcast::<ProcedureError>().unwrap();
    assert_eq!(
        reasons_of(err),
        vec![
            ProcedureInvalidReason::PatientIdEmpty,
            ProcedureInvalidReason::ProcedureTypeIdEmpty,
        ]
    );
}

#[test]
fn pro_125_read_form_answers_every_missing_field_at_once() {
    let err = Procedure::read_form("", "", "", None).unwrap_err();
    assert_eq!(
        reasons_of(err),
        vec![
            ProcedureInvalidReason::PatientIdEmpty,
            ProcedureInvalidReason::ProcedureTypeIdEmpty,
            ProcedureInvalidReason::ProcedureDateEmpty,
            ProcedureInvalidReason::BilledAmountEmpty,
        ]
    );
}

#[test]
fn pro_257a_the_fields_of_an_edit_and_its_payment_date_are_refused_at_once() {
    use ProcedureInvalidReason::{PaymentDateEmpty, PaymentDateInvalid, ProcedureDateEmpty};
    let complete = || Procedure::read_form("patient-1", "type-1", "2026-12-14", Some(45_000));
    let undated = || Procedure::read_form("patient-1", "type-1", "", Some(45_000));
    let reasons = |read: Result<((NaiveDate, i64), NaiveDate), ProcedureError>| match read {
        Err(ProcedureError::ProcedureInvalid { reasons }) => reasons,
        _ => Vec::new(),
    };

    for (edit, sent, expected) in [
        (complete(), " ", vec![PaymentDateEmpty]),
        (undated(), "", vec![ProcedureDateEmpty, PaymentDateEmpty]),
        (
            undated(),
            "2026-02-30",
            vec![ProcedureDateEmpty, PaymentDateInvalid],
        ),
        (undated(), "2026-12-20", vec![ProcedureDateEmpty]),
    ] {
        assert_eq!(reasons(Procedure::read_payment_date(sent, edit)), expected);
    }
}

#[test]
fn pro_125_read_form_refuses_a_malformed_date_beside_a_missing_type() {
    let err = Procedure::read_form("patient-1", "", "18/10/2026", Some(40_000)).unwrap_err();
    assert_eq!(
        reasons_of(err),
        vec![
            ProcedureInvalidReason::ProcedureTypeIdEmpty,
            ProcedureInvalidReason::ProcedureDateInvalid,
        ]
    );
}

#[test]
fn pro_125_read_form_refuses_a_two_digit_year() {
    let err = Procedure::read_form("patient-1", "pt-1", "24-12-26", Some(40_000)).unwrap_err();
    assert_eq!(
        reasons_of(err),
        vec![ProcedureInvalidReason::ProcedureDateInvalid]
    );
}

#[test]
fn pro_125_read_form_returns_the_date_and_the_amount_of_a_complete_form() {
    let read = Procedure::read_form("patient-1", "pt-1", "2026-10-18", Some(40_000)).unwrap();
    let expected = NaiveDate::from_ymd_opt(2026, 10, 18).unwrap();
    assert_eq!(read, (expected, 40_000));
}

#[test]
fn num_013_read_form_refuses_a_missing_amount_and_accepts_zero() {
    let read = |amount| Procedure::read_form("patient-1", "pt-1", "2026-10-18", amount);
    assert_eq!(
        reasons_of(read(None).unwrap_err()),
        vec![ProcedureInvalidReason::BilledAmountEmpty]
    );
    let (_, amount) = read(Some(0)).unwrap();
    assert_eq!(amount, 0);
}

#[test]
fn fpa_212_accepts_a_dispute_from_zero_to_below_the_billed_amount() {
    let procedure = Procedure::restore(
        "proc-1".to_string(),
        "patient-1".to_string(),
        None,
        "type-1".to_string(),
        NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
        50_000,
        PaymentMethod::None,
        None,
        None,
        None,
        ProcedureStatus::Created,
    );
    for (paid_amount, accepted) in [(-1, false), (0, true), (49_999, true), (50_000, false)] {
        assert_eq!(
            procedure.accepts_dispute(paid_amount),
            accepted,
            "paid {paid_amount}"
        );
    }
}

#[test]
fn ref_261_an_overpaid_procedure_keeps_its_write_off() {
    let stored = with_status(ProcedureStatus::PartiallyFundPaid, Some(30_000))
        .write_off(written_off_on())
        .expect("awaits the rest");
    let mut refunded = stored.clone();
    refunded.payment_status = ProcedureStatus::Overpaid;
    let mut settled = stored.clone();
    settled.payment_status = ProcedureStatus::FundPaid;

    let refunded = refunded.carry_write_off_of(&stored);
    let settled = settled.carry_write_off_of(&stored);

    assert_eq!(refunded.written_off_on(), Some(written_off_on()), "REF-261");
    assert_eq!(settled.written_off_on(), None, "PRO-343");
}
