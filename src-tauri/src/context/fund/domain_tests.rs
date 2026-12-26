use super::*;

fn payment_date() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 1, 15).unwrap()
}

// --- Fund ---

fn reasons(result: Result<Fund, FundError>) -> Vec<FundInvalidReason> {
    match result {
        Err(FundError::FundInvalid { reasons }) => reasons,
        other => panic!("expected FundInvalid, got {other:?}"),
    }
}

#[test]
fn a_fund_is_refused_for_every_empty_field_at_once() {
    let result = Fund::new("  ".to_string(), "".to_string());
    assert_eq!(
        reasons(result),
        vec![
            FundInvalidReason::IdentifierEmpty,
            FundInvalidReason::NameEmpty
        ]
    );
}

#[test]
fn a_fund_is_refused_for_its_empty_name_only() {
    let result = Fund::new("75".to_string(), " ".to_string());
    assert_eq!(reasons(result), vec![FundInvalidReason::NameEmpty]);
}

#[test]
fn a_new_fund_has_its_identifier_and_its_name_trimmed() {
    let fund = Fund::new(" 75 ".to_string(), "  CPAM 75 ".to_string())
        .expect("padded values are valid input");
    assert_eq!(fund.fund_identifier, "75");
    assert_eq!(fund.name, "CPAM 75");
}

#[test]
fn a_fund_from_a_workbook_has_its_identifier_and_its_name_trimmed() {
    let fund = Fund::new_with_temp_id(
        " 75 ".to_string(),
        "  CPAM 75 ".to_string(),
        "temp-1".to_string(),
    )
    .expect("padded values are valid input");
    assert_eq!(fund.fund_identifier, "75");
    assert_eq!(fund.name, "CPAM 75");
    assert_eq!(fund.temp_id.as_deref(), Some("temp-1"));
}

#[test]
fn an_edit_trims_and_keeps_the_id() {
    let stored = Fund::restore("f1".to_string(), "75".to_string(), "CPAM 75".to_string());
    let edited = stored
        .edit(" 59 ".to_string(), " CPAM 59".to_string())
        .expect("padded values are valid input");
    assert_eq!(edited.id, "f1");
    assert_eq!(edited.fund_identifier, "59");
    assert_eq!(edited.name, "CPAM 59");
}

#[test]
fn an_edit_is_refused_for_an_empty_identifier() {
    let stored = Fund::restore("f1".to_string(), "75".to_string(), "CPAM 75".to_string());
    let result = stored.edit("".to_string(), "CPAM 75".to_string());
    assert_eq!(reasons(result), vec![FundInvalidReason::IdentifierEmpty]);
}

#[test]
fn fund_new_rejects_empty_identifier() {
    assert!(Fund::new("".to_string(), "Name".to_string()).is_err());
}

#[test]
fn fund_new_rejects_empty_name() {
    assert!(Fund::new("ID".to_string(), "".to_string()).is_err());
}

// --- FundPaymentGroup ---

#[test]
fn fund_payment_group_new_success() {
    let g = FundPaymentGroup::new("fund-1".to_string(), payment_date(), 10000, vec![]).unwrap();
    assert!(!g.id.is_empty());
    assert_eq!(g.status, FundPaymentGroupStatus::Active);
    assert!(!g.is_locked);
}

#[test]
fn fund_payment_group_new_rejects_empty_fund_id() {
    assert!(FundPaymentGroup::new("".to_string(), payment_date(), 10000, vec![]).is_err());
}

#[test]
fn fund_payment_group_new_rejects_zero_amount() {
    assert!(FundPaymentGroup::new("fund-1".to_string(), payment_date(), 0, vec![]).is_err());
}

#[test]
fn fund_payment_group_new_rejects_negative_amount() {
    assert!(FundPaymentGroup::new("fund-1".to_string(), payment_date(), -100, vec![]).is_err());
}

#[test]
fn fund_payment_group_restore_bank_paid_is_locked() {
    let g = FundPaymentGroup::restore(
        "id".to_string(),
        "fund-1".to_string(),
        payment_date(),
        10000,
        vec![],
        FundPaymentGroupStatus::BankPaid,
        GroupOrigin::Payment,
    );
    assert!(g.is_locked);
    assert_eq!(g.status, FundPaymentGroupStatus::BankPaid);
}

#[test]
fn fund_payment_group_restore_active_not_locked() {
    let g = FundPaymentGroup::restore(
        "id".to_string(),
        "fund-1".to_string(),
        payment_date(),
        10000,
        vec![],
        FundPaymentGroupStatus::Active,
        GroupOrigin::Payment,
    );
    assert!(!g.is_locked);
}

#[test]
fn debt_057_a_new_group_builds_one_line_per_procedure() {
    let g = FundPaymentGroup::new(
        "fund-1".to_string(),
        payment_date(),
        10000,
        vec!["p1".to_string(), "p2".to_string()],
    )
    .unwrap();

    let procedures: Vec<&str> = g.lines.iter().map(|l| l.procedure_id.as_str()).collect();
    assert_eq!(procedures, vec!["p1", "p2"]);
    assert!(g.lines.iter().all(|l| l.fund_payment_group_id == g.id));
}

fn active_group() -> FundPaymentGroup {
    FundPaymentGroup::new(
        "fund-1".to_string(),
        payment_date(),
        10000,
        vec!["p1".to_string()],
    )
    .unwrap()
}

#[test]
fn todo_019_an_edit_changes_date_total_and_lines_and_keeps_the_rest() {
    let g = active_group();

    let edited = g
        .edit(
            NaiveDate::from_ymd_opt(2026, 2, 1).unwrap(),
            vec!["p2".to_string()],
            20000,
        )
        .unwrap();

    assert_eq!(edited.id, g.id);
    assert_eq!(edited.fund_id, g.fund_id);
    assert_eq!(edited.status, g.status);
    assert_eq!(
        edited.payment_date,
        NaiveDate::from_ymd_opt(2026, 2, 1).unwrap()
    );
    assert_eq!(edited.total_amount, 20000);
    assert_eq!(edited.lines.len(), 1);
    assert_eq!(edited.lines[0].procedure_id, "p2");
    assert_eq!(edited.lines[0].fund_payment_group_id, g.id);
}

#[test]
fn fpm_210_an_edit_to_a_total_not_above_0_is_refused() {
    for total in [0, -20_000] {
        let refusal = active_group().edit(payment_date(), vec!["p1".to_string()], total);

        assert!(
            matches!(refusal, Err(FundError::TotalAmountNotPositive)),
            "{total}"
        );
    }
}

#[test]
fn todo_019_confirm_bank_payment_settles_and_locks_the_group() {
    let mut g = active_group();

    g.confirm_bank_payment().expect("an active group");

    assert_eq!(g.status, FundPaymentGroupStatus::BankPaid);
    assert!(g.is_locked);
}

#[test]
fn test_640_bsm_037_confirm_bank_payment_refuses_a_settled_or_locked_group() {
    let mut settled = active_group();
    settled.confirm_bank_payment().expect("an active group");
    let mut locked = active_group();
    locked.is_locked = true;

    for group in [&mut settled, &mut locked] {
        let id = group.id.clone();
        assert!(matches!(
            group.confirm_bank_payment(),
            Err(FundError::BankPaymentAlreadyConfirmed { fund_payment_group_id }) if fund_payment_group_id == id
        ));
    }
}

#[test]
fn todo_019_revert_bank_payment_makes_the_group_active_again() {
    let mut g = active_group();
    g.confirm_bank_payment().expect("an active group");

    g.revert_bank_payment();

    assert_eq!(g.status, FundPaymentGroupStatus::Active);
    assert!(!g.is_locked);
}

// --- FundPaymentLine ---

#[test]
fn fund_payment_line_new_success() {
    let l = FundPaymentLine::new("group-1".to_string(), "proc-1".to_string()).unwrap();
    assert!(!l.id.is_empty());
    assert_eq!(l.fund_payment_group_id, "group-1");
    assert_eq!(l.procedure_id, "proc-1");
}

#[test]
fn fund_payment_line_new_rejects_empty_group_id() {
    assert!(FundPaymentLine::new("".to_string(), "proc-1".to_string()).is_err());
}

#[test]
fn fund_payment_line_new_rejects_empty_procedure_id() {
    assert!(FundPaymentLine::new("group-1".to_string(), "".to_string()).is_err());
}

// --- FundPaymentGroup::refund (DEBT-057, REF-100) ---

fn refund_date() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 10, 17).expect("a valid date")
}

#[test]
fn debt_057_a_refund_group_is_settled_with_its_negative_total_and_one_line() {
    let group = FundPaymentGroup::refund("f1".to_string(), refund_date(), 56_000, "p1".to_string())
        .expect("a positive refunded amount is valid");
    assert_eq!(group.total_amount, -56_000);
    assert_eq!(group.status, FundPaymentGroupStatus::BankPaid);
    assert!(group.is_locked);
    assert_eq!(group.fund_id, "f1");
    assert_eq!(group.payment_date, refund_date());
    assert_eq!(group.lines.len(), 1);
    assert_eq!(group.lines[0].procedure_id, "p1");
    assert_eq!(group.lines[0].fund_payment_group_id, group.id);
}

#[test]
fn ref_240_a_refund_group_is_not_deletable() {
    let group = FundPaymentGroup::refund("f1".to_string(), refund_date(), 56_000, "p1".to_string())
        .expect("a positive refunded amount is valid");
    assert_eq!(group.origin, GroupOrigin::Refund);
    assert!(matches!(
        group.ensure_deletable(),
        Err(FundError::RefundGroupProtected)
    ));
}

#[test]
fn ref_240_a_payment_group_is_deletable() {
    let group = FundPaymentGroup::new(
        "f1".to_string(),
        NaiveDate::from_ymd_opt(2026, 10, 17).unwrap(),
        56_000,
        vec!["p1".to_string()],
    )
    .expect("a valid group");
    assert_eq!(group.origin, GroupOrigin::Payment);
    assert!(group.ensure_deletable().is_ok());
}

#[test]
fn debt_057_a_refund_needs_its_procedure() {
    let result = FundPaymentGroup::refund("f1".to_string(), refund_date(), 56_000, "".to_string());
    assert!(
        matches!(result, Err(FundError::LineProcedureIdEmpty)),
        "{result:?}"
    );
}

// --- FundPaymentGroup::read_form (FPM-200, FPM-300A) ---

fn form_reasons(result: Result<NaiveDate, FundError>) -> Vec<FundPaymentGroupInvalidReason> {
    match result {
        Err(FundError::FundPaymentGroupInvalid { reasons }) => reasons,
        other => panic!("expected FundPaymentGroupInvalid, got {other:?}"),
    }
}

/// FPM-200, FPM-120 — an unknown fund is refused as missing, and a refused
/// procedure comes last, in the same answer.
#[test]
fn fpm_120_read_form_adds_what_the_stored_data_refuses() {
    let read = FormReadings {
        fund_unknown: true,
        procedures_refused: true,
    };

    assert_eq!(
        form_reasons(FundPaymentGroup::read_form(Some("gone"), "", 1, read)),
        vec![
            FundPaymentGroupInvalidReason::FundMissing,
            FundPaymentGroupInvalidReason::DateMissing,
            FundPaymentGroupInvalidReason::ProcedureRefused,
        ]
    );
}

#[test]
fn fpm_200_read_form_gives_every_refused_field_at_once() {
    assert_eq!(
        form_reasons(FundPaymentGroup::read_form(
            Some(" "),
            "",
            0,
            FormReadings::default()
        )),
        vec![
            FundPaymentGroupInvalidReason::FundMissing,
            FundPaymentGroupInvalidReason::DateMissing,
            FundPaymentGroupInvalidReason::NothingSelected,
        ]
    );
}

#[test]
fn fpm_200_read_form_refuses_a_date_that_does_not_exist_or_is_misshapen() {
    for date in [
        "2026-02-31",
        "26-01-15",
        "2026-01-15x",
        "2026 -1-15",
        "15/01/2026",
    ] {
        assert_eq!(
            form_reasons(FundPaymentGroup::read_form(
                Some("fund-1"),
                date,
                1,
                FormReadings::default()
            )),
            vec![FundPaymentGroupInvalidReason::DateInvalid],
            "{date}"
        );
    }
}

#[test]
fn fpm_200_read_form_accepts_a_one_digit_month_and_day() {
    let expected = NaiveDate::from_ymd_opt(2026, 3, 5).expect("a real date");
    assert!(matches!(
        FundPaymentGroup::read_form(Some("fund-1"), " 2026-3-5 ", 1, FormReadings::default()),
        Ok(date) if date == expected
    ));
}

#[test]
fn fpm_300a_read_form_does_not_judge_an_edit_s_fund() {
    assert_eq!(
        form_reasons(FundPaymentGroup::read_form(
            None,
            "2026-01-15",
            0,
            FormReadings::default()
        )),
        vec![FundPaymentGroupInvalidReason::NothingSelected]
    );
    assert!(FundPaymentGroup::read_form(None, "2026-01-15", 2, FormReadings::default()).is_ok());
}

#[test]
fn fpm_300b_an_edit_to_the_same_date_and_procedures_in_any_order_changes_nothing() {
    let ids = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let g = FundPaymentGroup::new(
        "fund-1".to_string(),
        payment_date(),
        10000,
        ids(&["p1", "p2"]),
    )
    .unwrap();
    let date = payment_date();
    assert!(g.is_unchanged_by(date, &ids(&["p2", "p1"])));
    assert!(!g.is_unchanged_by(date, &ids(&["p1"])));
    assert!(!g.is_unchanged_by(date.succ_opt().unwrap(), &ids(&["p1", "p2"])));
}
