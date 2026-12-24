use chrono::NaiveDate;

use super::*;
use crate::context::procedure::{PaymentMethod, ProcedureStatus};

fn day() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 1, 15).expect("a date")
}

fn procedure(patient: &str, billed: i64, paid: Option<i64>, status: ProcedureStatus) -> Procedure {
    Procedure::restore(
        "id".to_string(),
        patient.to_string(),
        None,
        "type-1".to_string(),
        day(),
        billed,
        PaymentMethod::None,
        None,
        None,
        paid,
        status,
    )
}

#[test]
fn pro_060_the_five_statistics_of_a_mixed_set() {
    let statistics = ProcedureStatistics::of(&[
        procedure("p1", 40_000, None, ProcedureStatus::Created),
        procedure("p1", 50_000, Some(50_000), ProcedureStatus::Reconciled),
        procedure(
            "p1",
            100_000,
            Some(30_000),
            ProcedureStatus::PartiallyReconciled,
        ),
        procedure("p2", 60_000, None, ProcedureStatus::FundPaid),
    ]);

    assert_eq!(
        statistics,
        ProcedureStatistics {
            patient_count: 2,
            procedure_count: 4,
            billed_total: 250_000,
            received_total: 140_000,
            awaited_total: 110_000,
        }
    );
}

#[test]
fn pro_060_an_overpaid_procedure_lowers_no_other_awaited_amount() {
    let statistics = ProcedureStatistics::of(&[
        procedure("p1", 50_000, Some(80_000), ProcedureStatus::Overpaid),
        procedure("p2", 20_000, None, ProcedureStatus::Created),
    ]);

    assert_eq!(statistics.received_total, 80_000);
    assert_eq!(statistics.awaited_total, 20_000);
}

#[test]
fn pro_060_a_missing_paid_amount_is_the_billed_one_in_a_status_paid_in_full() {
    let in_full: Vec<ProcedureStatus> = ProcedureStatus::ALL
        .into_iter()
        .filter(|status| {
            let one = ProcedureStatistics::of(&[procedure("p1", 50_000, None, *status)]);
            assert_eq!(one.received_total + one.awaited_total, 50_000);
            one.received_total == 50_000
        })
        .collect();

    assert_eq!(
        in_full,
        [
            ProcedureStatus::Reconciled,
            ProcedureStatus::DirectlyPaid,
            ProcedureStatus::FundPaid,
            ProcedureStatus::ImportDirectlyPaid,
            ProcedureStatus::ImportFundPaid,
        ]
    );
}

#[test]
fn pro_060a_342a_a_write_off_lowers_the_awaited_total_and_no_other_statistic() {
    let written = procedure("p1", 45_000, None, ProcedureStatus::Created);
    let rest = [
        procedure("p2", 50_000, None, ProcedureStatus::Created),
        procedure("p3", 45_000, Some(45_000), ProcedureStatus::FundPaid),
        procedure("p3", 45_000, Some(45_000), ProcedureStatus::FundPaid),
    ];
    let before = ProcedureStatistics::of(&[std::slice::from_ref(&written), &rest[..]].concat());
    assert_eq!(before.awaited_total, 95_000);

    let written_off = written.write_off(day()).expect("a write-off");
    let after = ProcedureStatistics::of(&[&[written_off], &rest[..]].concat());

    assert_eq!(
        after,
        ProcedureStatistics {
            awaited_total: 50_000,
            ..before
        }
    );
}
