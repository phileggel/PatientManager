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
