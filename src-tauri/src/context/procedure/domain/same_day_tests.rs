use crate::context::procedure::{PaymentMethod, Procedure, ProcedureStatus};
use chrono::NaiveDate;

fn procedure(id: &str, day: u32, billed_amount: i64) -> Procedure {
    Procedure::restore(
        id.to_string(),
        "patient-1".to_string(),
        None,
        "type-1".to_string(),
        NaiveDate::from_ymd_opt(2026, 12, day).expect("a real date"),
        billed_amount,
        PaymentMethod::None,
        None,
        None,
        None,
        ProcedureStatus::Created,
    )
}

fn ids(procedures: &[Procedure]) -> Vec<&str> {
    procedures.iter().map(|p| p.id.as_str()).collect()
}

#[test]
fn pro_350_gives_those_of_the_day_in_the_order_they_were_recorded() {
    let typed = procedure("typed", 14, 38_000);
    let recorded = vec![
        procedure("the-day-before", 13, 38_000),
        procedure("second", 14, 60_000),
        procedure("first", 14, 45_000),
        procedure("free", 14, 0),
    ];

    assert_eq!(
        ids(&typed.already_on_its_day(recorded)),
        ["second", "first", "free"]
    );
}

#[test]
fn pro_350_whatever_the_type_the_fund_and_the_status() {
    let mut other = procedure("other", 14, 60_000);
    other.procedure_type_id = "type-2".to_string();
    other.fund_id = Some("fund-1".to_string());
    other.payment_status = ProcedureStatus::Reconciled;

    let recorded = procedure("typed", 14, 38_000).already_on_its_day(vec![other]);

    assert_eq!(ids(&recorded), ["other"]);
}

#[test]
fn pro_350_leaves_out_another_patient() {
    let mut other = procedure("other", 14, 60_000);
    other.patient_id = "patient-2".to_string();

    assert!(procedure("typed", 14, 38_000)
        .already_on_its_day(vec![other])
        .is_empty());
}

#[test]
fn pro_351_a_negative_procedure_counts_on_neither_side() {
    let positive = procedure("positive", 14, 45_000);
    let negative = procedure("negative", 14, -45_000);

    assert!(positive
        .already_on_its_day(vec![negative.clone()])
        .is_empty());
    assert!(negative.already_on_its_day(vec![positive]).is_empty());
}
