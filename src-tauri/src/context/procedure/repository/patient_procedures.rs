//! A patient's procedures: read, counted, given to another patient.

use anyhow::Context;
use chrono::NaiveDate;
use sqlx::SqlitePool;

use super::procedure::{ProcedureRow, SqliteProcedureRepository};
use crate::context::procedure::domain::Procedure;
use crate::shared::logger::BACKEND;

/// In the order they were recorded (PRO-270).
pub(super) async fn of_patient(
    pool: &SqlitePool,
    patient_id: &str,
) -> anyhow::Result<Vec<Procedure>> {
    tracing::trace!(target: BACKEND, patient_id = %patient_id, "Fetching procedures by patient_id");

    let rows = sqlx::query_as!(
        ProcedureRow,
        r#"
        SELECT id, patient_id, fund_id, procedure_type_id, procedure_date AS "procedure_date: NaiveDate", billed_amount, payment_method, fund_reconciliation_date AS "fund_reconciliation_date?: NaiveDate", confirmed_payment_date AS "confirmed_payment_date?: NaiveDate", paid_amount, payment_status, written_off_on AS "written_off_on?: NaiveDate"
        FROM procedure
        WHERE patient_id = $1
        ORDER BY rowid
        "#,
        patient_id,
    )
    .fetch_all(pool)
    .await
    .context("Failed to fetch procedures by patient_id")?;

    Ok(rows.into_iter().map(Procedure::from).collect())
}

impl SqliteProcedureRepository {
    /// PRO-296 — how many procedures name `patient_id`, on a connection the caller
    /// owns (ADR-003).
    pub async fn count_with_patient_in(
        conn: &mut sqlx::SqliteConnection,
        patient_id: &str,
    ) -> anyhow::Result<usize> {
        let count = sqlx::query_scalar!(
            r#"SELECT COUNT(*) AS "count!: i64" FROM "procedure" WHERE patient_id = ?"#,
            patient_id,
        )
        .fetch_one(conn)
        .await
        .context("Failed to count the procedures of a patient")?;
        usize::try_from(count).context("A procedure count out of range")
    }

    /// PDU-021 — attach every procedure of one patient to another, on a connection the caller owns (a unit of work, ADR-003).
    /// Returns how many moved.
    pub async fn reassign_patient_in(
        conn: &mut sqlx::SqliteConnection,
        from_patient_id: &str,
        to_patient_id: &str,
    ) -> anyhow::Result<u64> {
        let result = sqlx::query!(
            r#"UPDATE "procedure" SET patient_id = $2 WHERE patient_id = $1"#,
            from_patient_id,
            to_patient_id,
        )
        .execute(conn)
        .await
        .with_context(|| "Failed to move procedures to another patient")?;

        Ok(result.rows_affected())
    }
}

#[cfg(test)]
#[path = "patient_procedures_tests.rs"]
mod tests;
