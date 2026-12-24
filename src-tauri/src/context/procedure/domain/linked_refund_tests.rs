use super::*;
use crate::context::procedure::domain::PaymentMethod;

fn day(d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 9, d).unwrap()
}

/// A procedure of 14/09/2026 unless told otherwise, of `patient` at `fund`.
fn paid(id: &str, patient: &str, fund: &str, on: u32, received: i64) -> PaidProcedure {
    PaidProcedure {
        procedure: Procedure::restore(
            id.to_string(),
            patient.to_string(),
            Some(fund.to_string()),
            "visit".to_string(),
            day(on),
            received,
            PaymentMethod::BankTransfer,
            None,
            None,
            Some(received),
            ProcedureStatus::FundPaid,
        ),
        patient_name: None,
        patient_ssn: None,
    }
}

/// Claire's line of 14/09/2026: -76,80 €.
fn line() -> Procedure {
    Procedure::restore(
        "line".to_string(),
        "claire".to_string(),
        Some("fund".to_string()),
        "imported".to_string(),
        day(14),
        -76_800,
        PaymentMethod::None,
        Some(day(20)),
        None,
        Some(-76_800),
        ProcedureStatus::Reconciled,
    )
}

/// Claire's line, at the only fund of its name.
fn looked_for() -> NegativeLine {
    line().as_negative_line(vec!["fund".to_string()])
}

fn ids(list: &[PaidProcedure]) -> Vec<&str> {
    list.iter().map(|p| p.procedure.id.as_str()).collect()
}

#[test]
fn ref_251_the_exact_sources_share_patient_fund_and_amount_the_latest_first() {
    let sources = RefundSources::of(
        &looked_for(),
        vec![
            paid("old", "claire", "fund", 2, 76_800),
            paid("recent", "claire", "fund", 14, 76_800),
            paid("other-amount", "claire", "fund", 14, 80_000),
            paid("other-fund", "claire", "fund-2", 14, 76_800),
            paid("other-patient", "julie", "fund", 14, 76_800),
        ],
    );

    assert_eq!(ids(&sources.exact), ["recent", "old"]);
}

#[test]
fn ref_252_the_nearby_sources_are_the_patients_own_then_the_closest() {
    let sources = RefundSources::of(
        &looked_for(),
        vec![
            paid("day-before", "julie", "fund-2", 13, 10_000),
            paid("same-day", "julie", "fund", 14, 76_800),
            paid("out-of-window", "julie", "fund", 16, 76_800),
            paid("hers-far", "claire", "fund", 2, 80_000),
            paid("hers-close", "claire", "fund", 12, 80_000),
        ],
    );

    assert!(sources.exact.is_empty());
    assert_eq!(
        ids(&sources.nearby),
        ["hers-close", "hers-far", "same-day", "day-before"]
    );
}

#[test]
fn ref_010_251_a_procedure_already_overpaid_is_not_offered() {
    let mut overpaid = paid("overpaid", "claire", "fund", 14, 76_800);
    overpaid.procedure = overpaid.procedure.become_overpaid();

    let sources = RefundSources::of(&looked_for(), vec![overpaid]);

    assert_eq!(sources, RefundSources::default());
}

#[test]
fn fpa_160_a_line_over_a_period_is_searched_around_both_ends() {
    let period = NegativeLine {
        patient_id: None,
        last_day: day(18),
        ..looked_for()
    };

    let sources = RefundSources::of(
        &period,
        vec![
            paid("before", "claire", "fund", 12, 76_800),
            paid("within", "claire", "fund", 16, 76_800),
            paid("day-after", "claire", "fund", 19, 76_800),
        ],
    );

    assert_eq!(ids(&sources.nearby), ["within", "day-after"]);
}

#[test]
fn ref_254_only_an_amount_taken_back_and_not_yet_a_refund_is_linkable() {
    let refund = line().become_refund_of(&paid("s", "claire", "fund", 14, 76_800).procedure);

    assert!(line().is_linkable_line());
    assert!(!refund.is_linkable_line());
    assert!(!paid("s", "claire", "fund", 14, 76_800)
        .procedure
        .is_linkable_line());
}

#[test]
fn ref_253_256_a_linked_line_takes_the_type_and_comes_back_as_its_group_is() {
    let linked = line().become_refund_of(&paid("s", "julie", "fund", 2, 80_000).procedure);

    let expected = |status| {
        let mut expected = line();
        expected.procedure_type_id = "visit".to_string();
        expected.payment_status = status;
        expected
    };
    assert_eq!(linked, expected(ProcedureStatus::OverpaymentRefund));
    assert_eq!(
        linked.clone().undo_refund(false),
        expected(ProcedureStatus::Reconciled)
    );
    assert_eq!(
        linked.undo_refund(true),
        expected(ProcedureStatus::FundPaid)
    );
}

#[test]
fn ref_258_a_linked_refund_takes_the_fields_of_its_wire_and_keeps_its_status() {
    let linked = line().become_refund_of(&paid("s", "claire", "fund", 14, 76_800).procedure);

    let by_hand = linked.clone().settle_by_fund_group(day(25)).unwrap();
    let by_statement = linked.clone().settle_by_statement(day(25));

    for settled in [&by_hand, &by_statement] {
        assert_eq!(settled.payment_status, ProcedureStatus::OverpaymentRefund);
        assert_eq!(settled.payment_method, PaymentMethod::BankTransfer);
        assert_eq!(settled.confirmed_payment_date, Some(day(25)));
        assert_eq!(settled.paid_amount, Some(-76_800));
    }
    assert_eq!(by_hand.revert_fund_payment(), linked);
}

/// REF-251 — a line whose fund is unknown has no exact source, even one whose own
/// fund is unknown too.
#[test]
fn ref_251_no_source_is_exact_while_the_fund_is_unknown() {
    let mut fundless = paid("fundless", "claire", "fund", 14, 76_800);
    fundless.procedure.fund_id = None;
    let unknown_fund = NegativeLine {
        fund_ids: vec![],
        ..looked_for()
    };

    let sources = RefundSources::of(&unknown_fund, vec![fundless]);

    assert_eq!(ids(&sources.exact), Vec::<&str>::new());
    assert_eq!(ids(&sources.nearby), ["fundless"]);
}

/// FPA-244 — no SSN, or a blank one, is not another SSN.
#[test]
fn fpa_244_only_a_different_ssn_held_is_another_one() {
    for (held, other) in [
        (None, false),
        (Some(" "), false),
        (Some("1234"), false),
        (Some("5678"), true),
    ] {
        let mut source = paid("source", "claire", "fund", 14, 76_800);
        source.patient_ssn = held.map(str::to_string);
        assert_eq!(source.has_other_ssn("1234"), other, "{held:?}");
    }
}

/// FPA-055, REF-251 — a fund recorded twice is one fund for the search.
#[test]
fn fpa_055_ref_251_a_source_of_either_spelling_of_the_fund_is_exact() {
    let twice = line().as_negative_line(vec!["fund".to_string(), "fund-again".to_string()]);

    let sources = RefundSources::of(
        &twice,
        vec![
            paid("one", "claire", "fund", 14, 76_800),
            paid("other", "claire", "fund-again", 13, 76_800),
            paid("elsewhere", "claire", "fund-2", 14, 76_800),
        ],
    );

    assert_eq!(ids(&sources.exact), ["one", "other"]);
    assert_eq!(ids(&sources.nearby), ["elsewhere"]);
}
