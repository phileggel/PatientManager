use super::*;
use crate::context::procedure::PaymentMethod;
use chrono::NaiveDate;

fn day(day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 9, day).expect("a real date")
}

fn recorded_as(status: ProcedureStatus) -> Procedure {
    Procedure::restore(
        "procedure-1".to_string(),
        "patient-1".to_string(),
        Some("fund-1".to_string()),
        "type-1".to_string(),
        day(14),
        76_800,
        PaymentMethod::BankTransfer,
        Some(day(20)),
        Some(day(25)),
        Some(40_000),
        status,
    )
}

/// Every change an edit can make but the type's, each with its name.
fn changes_beyond_the_type(recorded: &Procedure) -> [(&'static str, Procedure); 4] {
    let with = |change: fn(&mut Procedure)| {
        let mut sent = recorded.clone();
        change(&mut sent);
        sent
    };
    [
        ("patient", with(|p| p.patient_id = "patient-2".to_string())),
        ("fund", with(|p| p.fund_id = None)),
        ("date", with(|p| p.procedure_date = day(15))),
        ("billed amount", with(|p| p.billed_amount = 60_000)),
    ]
}

fn retyped(recorded: &Procedure) -> Procedure {
    let mut sent = recorded.clone();
    sent.procedure_type_id = "type-2".to_string();
    sent
}

#[test]
fn pro_190_a_procedure_linked_to_a_payment_changes_its_type_only() {
    let paid = ProcedureStatus::blocking().filter(|s| *s != ProcedureStatus::OverpaymentRefund);
    for status in paid {
        let recorded = recorded_as(status);
        for (field, sent) in changes_beyond_the_type(&recorded) {
            let refused = recorded.edited_as(sent, false);
            assert!(
                matches!(refused, Err(ProcedureError::ProcedureEditTypeOnly)),
                "{status:?}, {field}: {refused:?}"
            );
        }
        let sent = retyped(&recorded);
        let edited = recorded
            .edited_as(sent.clone(), false)
            .expect("the type alone");
        assert_eq!(edited.procedure, sent);
    }
}

#[test]
fn pro_190_a_procedure_no_payment_holds_changes_every_field() {
    let recorded = recorded_as(ProcedureStatus::Created);
    for (field, sent) in changes_beyond_the_type(&recorded) {
        let edited = recorded.edited_as(sent.clone(), false).expect(field);
        assert_eq!(edited.procedure, sent, "{field}");
    }
}

#[test]
fn ref_200_a_refund_is_refused_even_with_nothing_changed() {
    let recorded = recorded_as(ProcedureStatus::OverpaymentRefund);
    for sent in [recorded.clone(), retyped(&recorded)] {
        let refused = recorded.edited_as(sent, false);
        assert!(
            matches!(refused, Err(ProcedureError::RefundProcedureNotEditable)),
            "{refused:?}"
        );
    }
}

#[test]
fn pro_250_the_status_and_the_payment_stay_as_recorded() {
    let recorded = recorded_as(ProcedureStatus::ImportFundPaid)
        .write_off(day(30))
        .expect("it still awaits an amount");
    let sent = Procedure::restore(
        recorded.id.clone(),
        recorded.patient_id.clone(),
        recorded.fund_id.clone(),
        recorded.procedure_type_id.clone(),
        recorded.procedure_date,
        recorded.billed_amount,
        PaymentMethod::Cash,
        None,
        None,
        None,
        ProcedureStatus::Created,
    );

    let edited = recorded
        .edited_as(sent, false)
        .expect("not linked to a payment");

    assert_eq!(edited.procedure, recorded);
    assert!(edited.is_unchanged);
}
