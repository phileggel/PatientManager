//! The procedures that wait for a payment: those a fund statement, a direct payment or a bank
//! statement may take. All are `Created`.

use anyhow::Context;
use chrono::NaiveDate;
use sqlx::SqlitePool;

use super::procedure::ProcedureRow;
use crate::context::procedure::domain::{
    ExpectedPaymentMethod, OpenProcedureCandidate, Procedure, ProcedureStatus,
    UnreconciledProcedure,
};
use crate::shared::logger::BACKEND;

/// The stored methods by which a fund is to pay, as the domain says (B45): a JSON array, so
/// that a query stays checked at compile time.
fn paid_by_a_fund() -> anyhow::Result<String> {
    let methods: Vec<_> = ExpectedPaymentMethod::by_a_fund()
        .map(ExpectedPaymentMethod::as_db_str)
        .collect();
    serde_json::to_string(&methods).context("Failed to list the payment methods")
}

/// Internal row type for procedure queries with SSN (used for reconciliation batching)
#[derive(sqlx::FromRow)]
struct ProcedureWithSSNRow {
    id: String,
    patient_id: String,
    fund_id: Option<String>,
    procedure_type_id: String,
    procedure_date: NaiveDate,
    billed_amount: i64,
    payment_method: Option<String>,
    fund_reconciliation_date: Option<NaiveDate>,
    confirmed_payment_date: Option<NaiveDate>,
    paid_amount: Option<i64>,
    payment_status: Option<String>,
    written_off_on: Option<NaiveDate>,
    expected_payment_method: String,
    ssn: String,
}

pub(super) async fn created_of_ssns(
    pool: &SqlitePool,
    ssns: &[String],
    start_date: NaiveDate,
    end_date: NaiveDate,
) -> anyhow::Result<Vec<(String, Procedure)>> {
    if ssns.is_empty() {
        return Ok(Vec::new());
    }

    tracing::debug!(
        target: BACKEND, ssn_count = ssns.len(),
        start = %start_date,
        end = %end_date,
        "Batch querying procedures by multiple SSNs (with SSN return for grouping)"
    );

    // sqlx::query_as! macros require static SQL; dynamic IN clauses with variable-length
    // lists cannot be expressed as compile-time macros. QueryBuilder with push_bind is the
    // recommended sqlx approach for this pattern.
    let mut builder = sqlx::QueryBuilder::new(
        "SELECT hp.id, hp.patient_id, hp.fund_id, hp.procedure_type_id,
                hp.procedure_date, hp.billed_amount, hp.payment_method,
                hp.fund_reconciliation_date, hp.confirmed_payment_date, hp.paid_amount,
                hp.payment_status, hp.written_off_on,
                hp.expected_payment_method, p.ssn
         FROM procedure hp
         JOIN patient p ON hp.patient_id = p.id
         WHERE p.ssn IN (",
    );
    let mut separated = builder.separated(", ");
    for ssn in ssns {
        separated.push_bind(ssn);
    }
    // Confining the matcher to `Created` procedures — `Reconciled` /
    // `PartiallyReconciled` rows belong to an existing fund-payment
    // group and re-matching them would surface ghost anomalies on a
    // PDF re-import. One the fund is not expected to pay is no line's (FPA-101).
    // The DB code is sourced from `as_db_str` to avoid diverging from the domain
    // serializer.
    separated
        .push_unseparated(")")
        .push_unseparated(" AND hp.procedure_date >= ")
        .push_bind_unseparated(start_date)
        .push_unseparated(" AND hp.procedure_date <= ")
        .push_bind_unseparated(end_date)
        .push_unseparated(" AND hp.payment_status = ")
        .push_bind_unseparated(ProcedureStatus::Created.as_db_str())
        .push_unseparated(" AND hp.expected_payment_method IN (SELECT value FROM json_each(")
        .push_bind_unseparated(paid_by_a_fund()?)
        .push_unseparated(")) ORDER BY p.ssn, hp.procedure_date ASC");

    let rows = builder
        .build_query_as::<ProcedureWithSSNRow>()
        .fetch_all(pool)
        .await?;

    tracing::info!(
        target: BACKEND, ssn_count = ssns.len(),
        procedure_count = rows.len(),
        "Batch procedure query with SSN completed"
    );

    Ok(rows
        .into_iter()
        .map(|row| {
            let ssn = row.ssn.clone();
            let proc_row = ProcedureRow {
                id: row.id,
                patient_id: row.patient_id,
                fund_id: row.fund_id,
                procedure_type_id: row.procedure_type_id,
                procedure_date: row.procedure_date,
                billed_amount: row.billed_amount,
                payment_method: row.payment_method,
                fund_reconciliation_date: row.fund_reconciliation_date,
                confirmed_payment_date: row.confirmed_payment_date,
                paid_amount: row.paid_amount,
                payment_status: row.payment_status,
                written_off_on: row.written_off_on,
                expected_payment_method: row.expected_payment_method,
            };
            (ssn, Procedure::from(proc_row))
        })
        .collect())
}

pub(super) async fn created_by_fund(
    pool: &SqlitePool,
    fund_id: &str,
) -> anyhow::Result<Vec<Procedure>> {
    tracing::debug!(target: BACKEND, fund_id = %fund_id, "Finding created procedures by fund");

    let methods = paid_by_a_fund()?;
    let rows = sqlx::query_as!(
        ProcedureRow,
        r#"
        SELECT hp.id, hp.patient_id, hp.fund_id, hp.procedure_type_id, hp.procedure_date AS "procedure_date: NaiveDate",
               hp.billed_amount, hp.payment_method, hp.fund_reconciliation_date AS "fund_reconciliation_date?: NaiveDate", hp.confirmed_payment_date AS "confirmed_payment_date?: NaiveDate",
               hp.paid_amount, hp.payment_status, hp.written_off_on AS "written_off_on?: NaiveDate",
               hp.expected_payment_method
        FROM procedure hp
        WHERE hp.fund_id = $1
          AND hp.payment_status = 'CREATED'
          AND hp.expected_payment_method IN (SELECT value FROM json_each($2))
        ORDER BY hp.procedure_date DESC
        "#,
        fund_id,
        methods,
    )
    .fetch_all(pool)
    .await
    .context("Failed to find created procedures by fund")?;

    Ok(rows.into_iter().map(Procedure::from).collect())
}

pub(super) async fn created_in_date_range(
    pool: &SqlitePool,
    date_min: NaiveDate,
    date_max: NaiveDate,
) -> anyhow::Result<Vec<Procedure>> {
    tracing::debug!(
        target: BACKEND, date_min = %date_min,
        date_max = %date_max,
        "Finding Created procedures in date range for direct payment"
    );

    let rows = sqlx::query_as!(
        ProcedureRow,
        r#"
        SELECT id, patient_id, fund_id, procedure_type_id, procedure_date AS "procedure_date: NaiveDate",
               billed_amount, payment_method, fund_reconciliation_date AS "fund_reconciliation_date?: NaiveDate", confirmed_payment_date AS "confirmed_payment_date?: NaiveDate",
               paid_amount, payment_status, written_off_on AS "written_off_on?: NaiveDate", expected_payment_method
        FROM "procedure"
        WHERE payment_status = 'CREATED'
          AND procedure_date BETWEEN $1 AND $2
        ORDER BY procedure_date DESC
        "#,
        date_min,
        date_max,
    )
    .fetch_all(pool)
    .await
    .context("Failed to find Created procedures in date range")?;

    Ok(rows.into_iter().map(Procedure::from).collect())
}

pub(super) async fn created_by_fund_before_date(
    pool: &SqlitePool,
    fund_id: &str,
    date: NaiveDate,
) -> anyhow::Result<Vec<Procedure>> {
    tracing::debug!(
        target: BACKEND, fund_id = %fund_id,
        date = %date,
        "Finding Created procedures by fund before date (R19)"
    );

    let methods = paid_by_a_fund()?;
    let rows = sqlx::query_as!(
        ProcedureRow,
        r#"
        SELECT id, patient_id, fund_id, procedure_type_id, procedure_date AS "procedure_date: NaiveDate",
               billed_amount, payment_method, fund_reconciliation_date AS "fund_reconciliation_date?: NaiveDate", confirmed_payment_date AS "confirmed_payment_date?: NaiveDate",
               paid_amount, payment_status, written_off_on AS "written_off_on?: NaiveDate", expected_payment_method
        FROM "procedure"
        WHERE fund_id = $1
          AND payment_status = 'CREATED'
          AND expected_payment_method IN (SELECT value FROM json_each($2))
          AND procedure_date <= $3
        ORDER BY procedure_date DESC
        "#,
        fund_id,
        methods,
        date,
    )
    .fetch_all(pool)
    .await
    .context("Failed to find Created procedures by fund before date")?;

    Ok(rows.into_iter().map(Procedure::from).collect())
}

/// A `Created` procedure that no fund payment line holds, which the fund and the bank
/// reconciliations both start from.
struct UnheldRow {
    procedure_id: String,
    procedure_date: NaiveDate,
    fund_id: Option<String>,
    billed_amount: i64,
    written_off: bool,
    expected_payment_method: String,
    patient_name: Option<String>,
    patient_ssn: Option<String>,
}

/// The `Created` procedures in no fund payment line, of a fund or of any (`None`), dated in a
/// period or whatever their date (`None`), by procedure date. That predicate is written here
/// once (#365); each read adds its own filter, the bank's giving the open procedures (BAS-112).
async fn created_and_unheld(
    pool: &SqlitePool,
    fund_id: Option<&str>,
    period: Option<(NaiveDate, NaiveDate)>,
) -> anyhow::Result<Vec<UnheldRow>> {
    let (from, to) = period.unzip();
    // The status alone is not enough: a `Created` procedure may already be on a payment line.
    sqlx::query_as!(
        UnheldRow,
        r#"
        SELECT p.id AS procedure_id,
               p.procedure_date AS "procedure_date: NaiveDate",
               p.fund_id,
               p.billed_amount,
               p.written_off_on IS NOT NULL AS "written_off!: bool",
               p.expected_payment_method,
               pat.name AS patient_name, pat.ssn AS patient_ssn
        FROM "procedure" p
        JOIN patient pat ON p.patient_id = pat.id
        WHERE p.payment_status = 'CREATED'
          AND p.id NOT IN (SELECT procedure_id FROM fund_payment_line)
          AND ($1 IS NULL OR p.fund_id = $1)
          AND ($2 IS NULL OR p.procedure_date BETWEEN $2 AND $3)
        ORDER BY p.procedure_date
        "#,
        fund_id,
        from,
        to
    )
    .fetch_all(pool)
    .await
    .context("Failed to find the created procedures in no fund payment line")
}

/// What the FPA-500 report and FPA-161's candidates start from: those of the period, one billed
/// at 0 included (owner, 2026-12-23).
pub(super) async fn unreconciled_in(
    pool: &SqlitePool,
    from: NaiveDate,
    to: NaiveDate,
) -> anyhow::Result<Vec<UnreconciledProcedure>> {
    let rows = created_and_unheld(pool, None, Some((from, to))).await?;
    Ok(rows
        .into_iter()
        .map(|row| UnreconciledProcedure {
            procedure_id: row.procedure_id,
            patient_name: row.patient_name,
            patient_ssn: row.patient_ssn,
            procedure_date: row.procedure_date,
            fund_id: row.fund_id,
            amount: Some(row.billed_amount),
            written_off: row.written_off,
            expected_payment_method: row.expected_payment_method.parse().unwrap_or_default(),
        })
        .collect())
}

/// BAS-112 — what a bank reconciliation offers for a fund: its open procedures, billed above
/// 0 and for it to pay, the oldest first, then by id.
pub(super) async fn candidates_of_fund(
    pool: &SqlitePool,
    fund_id: &str,
) -> anyhow::Result<Vec<OpenProcedureCandidate>> {
    let mut candidates: Vec<OpenProcedureCandidate> = created_and_unheld(pool, Some(fund_id), None)
        .await?
        .into_iter()
        .filter(|row| row.billed_amount > 0)
        .filter(|row| {
            (row.expected_payment_method.parse()).is_ok_and(ExpectedPaymentMethod::is_fund)
        })
        .map(|row| OpenProcedureCandidate {
            procedure_id: row.procedure_id,
            procedure_date: row.procedure_date,
            billed_amount: row.billed_amount,
            patient_name: row.patient_name,
        })
        .collect();
    candidates.sort_by(|a, b| {
        (a.procedure_date, &a.procedure_id).cmp(&(b.procedure_date, &b.procedure_id))
    });
    Ok(candidates)
}

#[cfg(test)]
#[path = "awaiting_payment_tests.rs"]
mod tests;
