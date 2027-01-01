use anyhow::{anyhow, Context};
use chrono::NaiveDate;
use sqlx::SqlitePool;

use super::{awaiting_payment, patient_procedures};
use crate::context::procedure::domain::{
    OpenProcedureCandidate, PaymentMethod, Procedure, ProcedureRepository, ProcedureStatus,
    UnreconciledProcedure,
};
use crate::shared::logger::BACKEND;

/// Internal row type for procedure database mapping
pub struct ProcedureRow {
    pub id: String,
    pub patient_id: String,
    pub fund_id: Option<String>,
    pub procedure_type_id: String,
    pub procedure_date: NaiveDate,
    pub billed_amount: i64,
    pub payment_method: Option<String>,
    pub fund_reconciliation_date: Option<NaiveDate>,
    pub confirmed_payment_date: Option<NaiveDate>,
    pub paid_amount: Option<i64>,
    pub payment_status: Option<String>,
    pub written_off_on: Option<NaiveDate>,
    pub expected_payment_method: String,
}

// Conversion function from row type to domain object
impl From<ProcedureRow> for Procedure {
    fn from(row: ProcedureRow) -> Self {
        let payment_method = row
            .payment_method
            .as_deref()
            .and_then(|s| s.parse::<PaymentMethod>().ok())
            .unwrap_or_default();

        let payment_status = row
            .payment_status
            .as_deref()
            .and_then(|s| s.parse::<ProcedureStatus>().ok())
            .unwrap_or_default();

        Procedure::restore(
            row.id,
            row.patient_id,
            row.fund_id,
            row.procedure_type_id,
            row.procedure_date,
            row.billed_amount,
            payment_method,
            row.fund_reconciliation_date,
            row.confirmed_payment_date,
            row.paid_amount,
            payment_status,
        )
        .with_stored_write_off(row.written_off_on)
        .expecting(row.expected_payment_method.parse().unwrap_or_default())
    }
}

pub struct SqliteProcedureRepository {
    pub(super) pool: SqlitePool,
}

impl SqliteProcedureRepository {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

impl SqliteProcedureRepository {
    /// Insert one procedure on a connection the caller owns — the write
    /// a unit of work calls (ADR-003).
    pub async fn insert_in(
        conn: &mut sqlx::SqliteConnection,
        procedure: &Procedure,
    ) -> anyhow::Result<()> {
        let payment_method_str = procedure.payment_method.as_db_str();
        let payment_status_str = procedure.payment_status.as_db_str();
        let expected_payment_method = procedure.expected_payment_method().as_db_str();

        tracing::trace!(
            target: BACKEND, procedure_id = %procedure.id,
            patient_id = %procedure.patient_id,
            "Inserting procedure into database (batch)"
        );

        sqlx::query!(
            r#"
                INSERT INTO procedure (id, patient_id, fund_id, procedure_type_id, procedure_date, billed_amount, payment_method, fund_reconciliation_date, confirmed_payment_date, paid_amount, payment_status, expected_payment_method)
                VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)
                "#,
            procedure.id,
            procedure.patient_id,
            procedure.fund_id,
            procedure.procedure_type_id,
            procedure.procedure_date,
            procedure.billed_amount,
            payment_method_str,
            procedure.fund_reconciliation_date,
            procedure.confirmed_payment_date,
            procedure.paid_amount,
            payment_status_str,
            expected_payment_method,
        )
        .execute(conn)
        .await
        .with_context(|| format!("Failed to insert procedure {}", procedure.id))?;

        Ok(())
    }

    /// Delete one procedure on a connection the caller owns (ADR-003). False when
    /// no row matched or a payment record still refers to it (PRO-030).
    pub async fn delete_in(conn: &mut sqlx::SqliteConnection, id: &str) -> anyhow::Result<bool> {
        match sqlx::query!("DELETE FROM procedure WHERE id = $1", id)
            .execute(conn)
            .await
        {
            Ok(result) => Ok(result.rows_affected() > 0),
            Err(sqlx::Error::Database(e)) if e.is_foreign_key_violation() => Ok(false),
            Err(e) => Err(e).with_context(|| anyhow!("Failed to delete procedure {id}")),
        }
    }

    /// Whether a procedure is stored, on a connection the caller owns (ADR-003).
    pub async fn exists_in(conn: &mut sqlx::SqliteConnection, id: &str) -> anyhow::Result<bool> {
        let found = sqlx::query_scalar!("SELECT 1 AS found FROM procedure WHERE id = $1", id)
            .fetch_optional(conn)
            .await
            .with_context(|| anyhow!("Failed to look up procedure {id}"))?;
        Ok(found.is_some())
    }

    /// Delete every procedure of a month (YYYY-MM)
    /// on a connection the caller owns (ADR-003). Returns the number of rows deleted.
    pub async fn delete_by_month_in(
        conn: &mut sqlx::SqliteConnection,
        month: &str,
    ) -> anyhow::Result<u64> {
        let pattern = format!("{month}-%");
        let result = sqlx::query!(
            r#"DELETE FROM procedure WHERE procedure_date LIKE ?"#,
            pattern
        )
        .execute(conn)
        .await
        .context("Failed to delete procedures by month")?;

        Ok(result.rows_affected())
    }

    /// Update one procedure on a connection the caller owns — the write
    /// behind `update_procedure`, also used by a unit of work that spans
    /// aggregates (ADR-003).
    pub async fn update_in(
        conn: &mut sqlx::SqliteConnection,
        procedure: &Procedure,
    ) -> anyhow::Result<()> {
        let payment_method_str = procedure.payment_method.as_db_str();
        let payment_status_str = procedure.payment_status.as_db_str();
        let expected_payment_method = procedure.expected_payment_method().as_db_str();
        // PRO-343, PRO-342B, REF-261: an update keeps the stored write-off while it
        // still holds, and clears it otherwise; it never sets one.
        let keeps_write_off = procedure.keeps_write_off();

        tracing::trace!(
            target: BACKEND,
            procedure_id = %procedure.id,
            "Updating procedure in database"
        );

        let written = sqlx::query!(
            r#"
            UPDATE procedure
            SET patient_id = $1, fund_id = $2, procedure_type_id = $3, procedure_date = $4, billed_amount = $5, payment_method = $6, fund_reconciliation_date = $7, confirmed_payment_date = $8, paid_amount = $9, payment_status = $10, expected_payment_method = $13,
                written_off_on = CASE WHEN $12 THEN written_off_on ELSE NULL END
            WHERE id = $11
            "#,
            procedure.patient_id,
            procedure.fund_id,
            procedure.procedure_type_id,
            procedure.procedure_date,
            procedure.billed_amount,
            payment_method_str,
            procedure.fund_reconciliation_date,
            procedure.confirmed_payment_date,
            procedure.paid_amount,
            payment_status_str,
            procedure.id,
            keeps_write_off,
            expected_payment_method,
        )
        .execute(conn)
        .await
        .with_context(|| format!("Failed to update procedure {}", procedure.id))?;

        crate::shared::uow::ensure_row_reached(&written, "procedure", &procedure.id)
    }
}

impl SqliteProcedureRepository {
    /// R24 — how many procedures use `procedure_type_id`, on a connection the caller
    /// owns (ADR-003).
    pub async fn count_with_type_in(
        conn: &mut sqlx::SqliteConnection,
        procedure_type_id: &str,
    ) -> anyhow::Result<usize> {
        let count = sqlx::query_scalar!(
            r#"SELECT COUNT(*) AS "count!: i64" FROM "procedure" WHERE procedure_type_id = ?"#,
            procedure_type_id,
        )
        .fetch_one(conn)
        .await
        .context("Failed to count the procedures of a procedure type")?;
        usize::try_from(count).context("A procedure count out of range")
    }

    /// PRO-291 — how many procedures use `fund_id`, on a connection the caller owns
    /// (ADR-003).
    pub async fn count_with_fund_in(
        conn: &mut sqlx::SqliteConnection,
        fund_id: &str,
    ) -> anyhow::Result<usize> {
        let count = sqlx::query_scalar!(
            r#"SELECT COUNT(*) AS "count!: i64" FROM "procedure" WHERE fund_id = ?"#,
            fund_id,
        )
        .fetch_one(conn)
        .await
        .context("Failed to count the procedures of a fund")?;
        usize::try_from(count).context("A procedure count out of range")
    }
}

#[async_trait::async_trait]
impl ProcedureRepository for SqliteProcedureRepository {
    #[allow(clippy::too_many_arguments, reason = "one argument per field")]
    async fn create_procedure(
        &self,
        patient_id: String,
        fund_id: Option<String>,
        procedure_type_id: String,
        procedure_date: NaiveDate,
        billed_amount: i64,
        payment_method: PaymentMethod,
        fund_reconciliation_date: Option<NaiveDate>,
        confirmed_payment_date: Option<NaiveDate>,
        paid_amount: Option<i64>,
        payment_status: ProcedureStatus,
    ) -> anyhow::Result<Procedure> {
        let procedure = Procedure::new(
            patient_id,
            fund_id,
            procedure_type_id,
            procedure_date,
            billed_amount,
            payment_method,
            fund_reconciliation_date,
            confirmed_payment_date,
            paid_amount,
            payment_status,
        )?;

        let payment_method_str = procedure.payment_method.as_db_str();
        let payment_status_str = procedure.payment_status.as_db_str();
        let expected_payment_method = procedure.expected_payment_method().as_db_str();

        tracing::trace!(
            target: BACKEND, procedure_id = %procedure.id,
            patient_id = %procedure.patient_id,
            "Inserting procedure into database"
        );

        sqlx::query!(
            r#"
            INSERT INTO procedure (id, patient_id, fund_id, procedure_type_id, procedure_date, billed_amount, payment_method, fund_reconciliation_date, confirmed_payment_date, paid_amount, payment_status, expected_payment_method)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)
            "#,
            procedure.id,
            procedure.patient_id,
            procedure.fund_id,
            procedure.procedure_type_id,
            procedure.procedure_date,
            procedure.billed_amount,
            payment_method_str,
            procedure.fund_reconciliation_date,
            procedure.confirmed_payment_date,
            procedure.paid_amount,
            payment_status_str,
            expected_payment_method,
        )
        .execute(&self.pool)
        .await?;

        tracing::trace!(target: BACKEND, procedure_id = %procedure.id, "Procedure inserted successfully");

        Ok(procedure)
    }

    async fn read_all_procedures(&self) -> anyhow::Result<Vec<Procedure>> {
        tracing::trace!(target: BACKEND, "Fetching all procedures from database");

        let rows = sqlx::query_as!(
            ProcedureRow,
            r#"
            SELECT id, patient_id, fund_id, procedure_type_id, procedure_date AS "procedure_date: NaiveDate", billed_amount, payment_method, fund_reconciliation_date AS "fund_reconciliation_date?: NaiveDate", confirmed_payment_date AS "confirmed_payment_date?: NaiveDate", paid_amount, payment_status, written_off_on AS "written_off_on?: NaiveDate", expected_payment_method
            FROM procedure ORDER BY rowid
            "#,
        )
        .fetch_all(&self.pool)
        .await?;

        Ok(rows.into_iter().map(Procedure::from).collect())
    }

    async fn read_procedure(&self, id: &str) -> anyhow::Result<Option<Procedure>> {
        tracing::trace!(target: BACKEND, procedure_id = %id, "Fetching procedure from database");

        let row = sqlx::query_as!(
            ProcedureRow,
            r#"
            SELECT id, patient_id, fund_id, procedure_type_id, procedure_date AS "procedure_date: NaiveDate", billed_amount, payment_method, fund_reconciliation_date AS "fund_reconciliation_date?: NaiveDate", confirmed_payment_date AS "confirmed_payment_date?: NaiveDate", paid_amount, payment_status, written_off_on AS "written_off_on?: NaiveDate", expected_payment_method
            FROM procedure
            WHERE id = $1
            "#,
            id,
        )
        .fetch_optional(&self.pool)
        .await?;

        Ok(row.map(Procedure::from))
    }

    async fn read_procedures_by_ids(&self, ids: &[String]) -> anyhow::Result<Vec<Procedure>> {
        tracing::debug!(target: BACKEND, count = ids.len(), "Fetching procedures by IDs");

        // One parameter however many ids: SQLite takes 32 766 at most in a query.
        let ids = serde_json::to_string(ids).context("Failed to encode the procedure ids")?;
        let rows = sqlx::query_as!(
            ProcedureRow,
            r#"
            SELECT id, patient_id, fund_id, procedure_type_id, procedure_date AS "procedure_date: NaiveDate", billed_amount, payment_method, fund_reconciliation_date AS "fund_reconciliation_date?: NaiveDate", confirmed_payment_date AS "confirmed_payment_date?: NaiveDate", paid_amount, payment_status, written_off_on AS "written_off_on?: NaiveDate", expected_payment_method
            FROM procedure
            WHERE id IN (SELECT value FROM json_each($1))
            "#,
            ids,
        )
        .fetch_all(&self.pool)
        .await
        .context("Failed to fetch procedures by IDs")?;

        Ok(rows.into_iter().map(Procedure::from).collect())
    }

    async fn read_procedures_by_patient_id(
        &self,
        patient_id: &str,
    ) -> anyhow::Result<Vec<Procedure>> {
        patient_procedures::of_patients(&self.pool, &[patient_id.to_string()]).await
    }

    async fn read_procedures_by_patient_ids(
        &self,
        patient_ids: &[String],
    ) -> anyhow::Result<Vec<Procedure>> {
        patient_procedures::of_patients(&self.pool, patient_ids).await
    }

    async fn update_procedure(&self, procedure: Procedure) -> anyhow::Result<Procedure> {
        let mut conn = self.pool.acquire().await?;
        Self::update_in(&mut conn, &procedure).await?;
        tracing::trace!(target: BACKEND, "Procedure updated successfully");
        Ok(procedure)
    }

    async fn delete_procedure(&self, id: &str) -> anyhow::Result<bool> {
        tracing::trace!(target: BACKEND, procedure_id = %id, "Deleting procedure from database");

        // PRO-030 — the foreign keys refuse a row a payment line, a bank link or a refund
        // record still refers to, so this repository names no other context's table.
        let mut conn = self
            .pool
            .acquire()
            .await
            .context("Failed to acquire a connection to delete a procedure")?;
        Self::delete_in(&mut conn, id).await
    }

    async fn find_procedures_by_ssns_and_date_range_with_ssn(
        &self,
        ssns: &[String],
        start_date: NaiveDate,
        end_date: NaiveDate,
    ) -> anyhow::Result<Vec<(String, Procedure)>> {
        awaiting_payment::created_of_ssns(&self.pool, ssns, start_date, end_date).await
    }

    async fn find_created_by_fund(&self, fund_id: &str) -> anyhow::Result<Vec<Procedure>> {
        awaiting_payment::created_by_fund(&self.pool, fund_id).await
    }

    async fn update_write_off(&self, procedure: &Procedure) -> anyhow::Result<bool> {
        tracing::trace!(target: BACKEND, procedure_id = %procedure.id, "Updating procedure write-off");
        let written_off_on = procedure.written_off_on();
        let updated = sqlx::query!(
            "UPDATE procedure SET written_off_on = $1 WHERE id = $2",
            written_off_on,
            procedure.id,
        )
        .execute(&self.pool)
        .await
        .with_context(|| {
            format!(
                "Failed to update the write-off of procedure {}",
                procedure.id
            )
        })?;
        Ok(updated.rows_affected() > 0)
    }

    async fn find_written_off(&self) -> anyhow::Result<Vec<Procedure>> {
        tracing::debug!(target: BACKEND, "Finding written-off procedures");
        let rows = sqlx::query_as!(
            ProcedureRow,
            r#"
            SELECT id, patient_id, fund_id, procedure_type_id, procedure_date AS "procedure_date: NaiveDate",
                   billed_amount, payment_method, fund_reconciliation_date AS "fund_reconciliation_date?: NaiveDate", confirmed_payment_date AS "confirmed_payment_date?: NaiveDate",
                   paid_amount, payment_status, written_off_on AS "written_off_on?: NaiveDate", expected_payment_method
            FROM "procedure"
            WHERE written_off_on IS NOT NULL
            ORDER BY procedure_date, rowid
            "#
        )
        .fetch_all(&self.pool)
        .await
        .context("Failed to find written-off procedures")?;

        Ok(rows.into_iter().map(Procedure::from).collect())
    }

    async fn find_unreconciled_by_date_range(
        &self,
        start_date: NaiveDate,
        end_date: NaiveDate,
    ) -> anyhow::Result<Vec<UnreconciledProcedure>> {
        tracing::debug!(target: BACKEND, start_date = %start_date, end_date = %end_date, "Finding unreconciled procedures by date range");

        awaiting_payment::unreconciled_in(&self.pool, start_date, end_date).await
    }

    async fn find_blocking_in_months(&self, months: &[String]) -> anyhow::Result<Vec<Procedure>> {
        let months = serde_json::to_string(months).context("Failed to list the months")?;
        // The statuses come from the domain (B45): a JSON array, so the query stays checked at compile time.
        let blocking: Vec<_> = ProcedureStatus::blocking()
            .map(ProcedureStatus::as_db_str)
            .collect();
        let blocking = serde_json::to_string(&blocking).context("Failed to list the statuses")?;
        let rows = sqlx::query_as!(
            ProcedureRow,
            r#"
            SELECT id, patient_id, fund_id, procedure_type_id, procedure_date AS "procedure_date: NaiveDate", billed_amount, payment_method, fund_reconciliation_date AS "fund_reconciliation_date?: NaiveDate", confirmed_payment_date AS "confirmed_payment_date?: NaiveDate", paid_amount, payment_status, written_off_on AS "written_off_on?: NaiveDate", expected_payment_method
            FROM "procedure"
            WHERE substr(procedure_date, 1, 7) IN (SELECT value FROM json_each(?))
              AND (
                  payment_status IN (SELECT value FROM json_each(?)) OR written_off_on IS NOT NULL
                  OR id IN (SELECT procedure_id FROM fund_payment_line)
                  OR id IN (SELECT procedure_id FROM bank_transfer_procedure_link)
                  OR id IN (SELECT source_procedure_id FROM procedure_refund)
                  OR id IN (SELECT refund_procedure_id FROM procedure_refund)
              )
            "#,
            months,
            blocking
        )
        .fetch_all(&self.pool)
        .await
        .context("Failed to find the blocking procedures of the months")?;

        Ok(rows.into_iter().map(Procedure::from).collect())
    }

    async fn find_created_in_date_range(
        &self,
        date_min: NaiveDate,
        date_max: NaiveDate,
    ) -> anyhow::Result<Vec<Procedure>> {
        awaiting_payment::created_in_date_range(&self.pool, date_min, date_max).await
    }

    async fn find_created_by_fund_before_date(
        &self,
        fund_id: &str,
        date: NaiveDate,
    ) -> anyhow::Result<Vec<Procedure>> {
        awaiting_payment::created_by_fund_before_date(&self.pool, fund_id, date).await
    }

    async fn find_open_by_fund_with_patient(
        &self,
        fund_id: &str,
    ) -> anyhow::Result<Vec<OpenProcedureCandidate>> {
        tracing::debug!(target: BACKEND, fund_id = %fund_id, "Finding open procedures by fund (BAS-112)");

        awaiting_payment::candidates_of_fund(&self.pool, fund_id).await
    }
}

#[cfg(test)]
#[path = "procedure_tests.rs"]
mod tests;
