use super::*;

/// FPM-361 — a group none of whose procedures is found has no period, and hides no other.
#[test]
fn fpm_361_a_group_with_no_procedure_found_has_no_period() {
    let on = |date| NaiveDate::from_ymd_opt(2026, 1, date).unwrap();
    let procedure = Procedure::new(
        "patient-1".into(),
        Some("f1".into()),
        "type-1".into(),
        on(10),
        1_000,
        crate::context::procedure::PaymentMethod::None,
        None,
        None,
        None,
        crate::context::procedure::ProcedureStatus::Reconciled,
    )
    .unwrap();
    let group = |procedure_id: &str| {
        FundPaymentGroup::new("f1".into(), on(20), 1_000, vec![procedure_id.into()]).unwrap()
    };
    let found = group(&procedure.id);
    let lost = group("gone");

    let periods = care_periods(&[lost, found.clone()], &[procedure]);

    assert_eq!(
        periods,
        [CarePeriod {
            group_id: found.id,
            start: on(10),
            end: on(10),
        }]
    );
}
