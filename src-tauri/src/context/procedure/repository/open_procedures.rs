//! What the fund and the bank reconciliations both start from: a `Created` procedure that no
//! fund payment line holds. That predicate is written here once (#365); each read adds its own
//! filter, the bank's giving the open procedures (BAS-112).

use anyhow::Context;
use chrono::NaiveDate;
use sqlx::SqlitePool;

use crate::context::procedure::domain::{OpenProcedureCandidate, UnreconciledProcedure};

struct UnheldRow {
    procedure_id: String,
    procedure_date: NaiveDate,
    fund_id: Option<String>,
    billed_amount: i64,
    written_off: bool,
    patient_name: Option<String>,
    patient_ssn: Option<String>,
}

/// The `Created` procedures in no fund payment line, of a fund or of any (`None`), dated in a
/// period or whatever their date (`None`), by procedure date.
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
        })
        .collect())
}

/// BAS-112 — what a bank reconciliation offers for a fund: its open procedures billed above
/// 0, the oldest first, then by id.
pub(super) async fn candidates_of_fund(
    pool: &SqlitePool,
    fund_id: &str,
) -> anyhow::Result<Vec<OpenProcedureCandidate>> {
    let mut candidates: Vec<OpenProcedureCandidate> = created_and_unheld(pool, Some(fund_id), None)
        .await?
        .into_iter()
        .filter(|row| row.billed_amount > 0)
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
