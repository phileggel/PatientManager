use chrono::NaiveDate;

use super::*;
use crate::context::procedure::PaymentMethod;

fn procedure(fund: Option<&str>, status: ProcedureStatus) -> Procedure {
    Procedure::new(
        "patient-1".into(),
        fund.map(str::to_string),
        "type-1".into(),
        NaiveDate::from_ymd_opt(2026, 1, 10).unwrap(),
        1_000,
        PaymentMethod::None,
        None,
        None,
        None,
        status,
    )
    .unwrap()
}

/// FPM-120 — a procedure the group keeps is not judged again, but one that is
/// gone is refused, so the total never leaves out a line.
#[test]
fn fpm_120_a_kept_procedure_is_refused_only_when_gone() {
    let kept = procedure(Some("f1"), ProcedureStatus::Reconciled);
    let given = vec![kept.id.clone()];
    let keeps = |_: &str| false;

    assert!(!refuses(
        &given,
        keeps,
        std::slice::from_ref(&kept),
        Some("f1")
    ));
    assert!(refuses(&given, keeps, &[], Some("f1")));
}

/// FPM-120, FPM-121 — an added procedure of no fund is refused against a fund,
/// and not judged without one.
#[test]
fn fpm_120_an_added_procedure_of_no_fund() {
    let loose = procedure(None, ProcedureStatus::Created);
    let given = vec![loose.id.clone()];
    let found = std::slice::from_ref(&loose);

    assert!(refuses(&given, |_| true, found, Some("f1")));
    assert!(!refuses(&given, |_| true, found, None));
}

/// FPM-210 — a procedure kept leaves the total, one taken out takes what the fund paid
/// (its billed amount when none is recorded), one added brings its billed amount.
#[test]
fn fpm_210_the_total_follows_what_the_fund_paid() {
    let [mut disputed, unrecorded, added] =
        [(); 3].map(|()| procedure(Some("f1"), ProcedureStatus::Reconciled));
    disputed.paid_amount = Some(900);
    let group = FundPaymentGroup::new(
        "f1".into(),
        NaiveDate::from_ymd_opt(2026, 1, 20).unwrap(),
        1_900,
        vec![disputed.id.clone(), unrecorded.id.clone()],
    )
    .unwrap();
    let procedures = [disputed.clone(), unrecorded.clone(), added.clone()];
    let total = |staying: &[&Procedure]| {
        let staying = staying.iter().map(|p| p.id.clone()).collect();
        total_after(&group, &procedures, &staying)
    };

    assert_eq!(total(&[&disputed, &unrecorded]), 1_900);
    assert_eq!(total(&[&unrecorded]), 1_000);
    assert_eq!(total(&[&disputed]), 900);
    assert_eq!(total(&[&disputed, &unrecorded, &added]), 2_900);
    assert_eq!(total(&[]), 0);
}
