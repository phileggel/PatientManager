use super::*;
use crate::context::procedure::{PaymentMethod, ProcedureStatus};

fn date(text: &str) -> NaiveDate {
    NaiveDate::parse_from_str(text, "%Y-%m-%d").expect("a date")
}

fn procedure(patient: &str, type_id: &str, on: &str, billed: i64) -> Procedure {
    Procedure::restore(
        format!("{patient}-{on}"),
        patient.to_string(),
        None,
        type_id.to_string(),
        date(on),
        billed,
        PaymentMethod::None,
        None,
        None,
        None,
        ProcedureStatus::Created,
    )
}

fn paid(mut procedure: Procedure, on: &str, amount: Option<i64>) -> Procedure {
    procedure.confirmed_payment_date = Some(date(on));
    procedure.paid_amount = amount;
    procedure
}

fn procedure_type(id: &str, category: Option<&str>) -> ProcedureType {
    ProcedureType::restore(
        id.to_string(),
        id.to_string(),
        0,
        category.map(str::to_string),
    )
}

fn year(metrics: &YearlyMetrics, year: i32) -> &YearMetrics {
    metrics
        .years
        .iter()
        .find(|y| y.year == year)
        .expect("the year is listed")
}

#[test]
fn test_426_the_years_of_a_procedure_or_a_payment_are_listed_once_the_latest_first() {
    let metrics = YearlyMetrics::of(
        &[
            procedure("p-1", "t", "2023-01-01", 0),
            procedure("p-1", "t", "2023-06-01", 0),
            paid(procedure("p-1", "t", "2024-12-01", 0), "2025-02-15", None),
        ],
        &[],
    );

    let years: Vec<i32> = metrics.years.iter().map(|y| y.year).collect();
    assert_eq!(years, [2025, 2024, 2023]);
}

#[test]
fn test_426_a_year_has_twelve_months_those_without_a_procedure_at_zero() {
    let metrics = YearlyMetrics::of(
        &[procedure("p-1", "t", "2025-03-10", 25_000)],
        &[procedure_type("t", Some("Care"))],
    );

    let table = &year(&metrics, 2025).procedures;
    assert_eq!(table.months.len(), 12);
    let empty = MonthMetrics {
        patient_count: 0,
        procedure_count: 0,
        amounts: vec![0],
    };
    assert_eq!(table.months[0], empty);
    assert_eq!(table.months[2].procedure_count, 1);
}

#[test]
fn test_426_procedures_count_by_their_date_with_the_billed_amounts_per_category() {
    let metrics = YearlyMetrics::of(
        &[
            procedure("p-1", "a", "2025-01-05", 25_000),
            procedure("p-1", "a", "2025-01-20", 15_000),
            procedure("p-2", "b", "2025-01-31", 7_000),
            procedure("p-1", "a", "2024-01-05", 99_000),
        ],
        &[
            procedure_type("a", Some("Care")),
            procedure_type("b", Some("Advice")),
        ],
    );

    assert_eq!(
        metrics.categories,
        [Some("Advice".to_string()), Some("Care".to_string())]
    );
    let of_2025 = year(&metrics, 2025);
    assert_eq!(of_2025.procedure_count, 3);
    assert_eq!(of_2025.procedures.months[0].procedure_count, 3);
    assert_eq!(of_2025.procedures.months[0].amounts, [7_000, 40_000]);
    assert_eq!(of_2025.payments.months[0].procedure_count, 0);
}

#[test]
fn test_426_payments_count_by_their_confirmed_date_with_the_paid_amounts() {
    let metrics = YearlyMetrics::of(
        &[
            paid(
                procedure("p-1", "t", "2024-12-01", 50_000),
                "2025-02-15",
                Some(30_000),
            ),
            paid(
                procedure("p-2", "t", "2024-12-02", 50_000),
                "2025-02-16",
                None,
            ),
            paid(
                procedure("p-3", "t", "2024-12-03", 50_000),
                "2025-02-17",
                Some(0),
            ),
        ],
        &[procedure_type("t", Some("Care"))],
    );

    let of_2025 = year(&metrics, 2025);
    assert_eq!(of_2025.procedure_count, 0);
    assert_eq!(
        of_2025.payments.months[1],
        MonthMetrics {
            patient_count: 1,
            procedure_count: 1,
            amounts: vec![30_000],
        }
    );
    assert_eq!(of_2025.payments.patient_count, 1);
}

#[test]
fn test_426_a_patient_counts_once_a_month_and_once_a_year() {
    let metrics = YearlyMetrics::of(
        &[
            procedure("p-1", "t", "2025-03-01", 0),
            procedure("p-1", "t", "2025-03-15", 0),
            procedure("p-2", "t", "2025-06-01", 0),
            procedure("p-1", "t", "2025-09-01", 0),
        ],
        &[],
    );

    let table = &year(&metrics, 2025).procedures;
    assert_eq!(table.months[2].patient_count, 1);
    assert_eq!(table.patient_count, 2);
}

#[test]
fn test_426_a_type_without_a_category_and_an_unknown_type_share_the_nameless_one() {
    let metrics = YearlyMetrics::of(
        &[
            procedure("p-1", "bare", "2025-05-01", 10_000),
            procedure("p-1", "blank", "2025-05-02", 2_000),
            procedure("p-1", "unknown", "2025-05-03", 300),
        ],
        &[
            procedure_type("bare", None),
            procedure_type("blank", Some("")),
        ],
    );

    assert_eq!(metrics.categories, [None]);
    assert_eq!(year(&metrics, 2025).procedures.months[4].amounts, [12_300]);
}
