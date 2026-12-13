use anyhow::{anyhow, Context};
use chrono::NaiveDate;
use sqlx::SqlitePool;

use crate::context::procedure::domain::{
    OpenProcedureCandidate, PaymentMethod, Procedure, ProcedureRepository, ProcedureStatus,
    UnreconciledProcedure,
};
use crate::shared::logger::BACKEND;

/// Internal row type for procedure database mapping
#[derive(sqlx::FromRow)]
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
}

/// Internal row type for procedure queries with SSN (used for reconciliation batching)
#[derive(sqlx::FromRow)]
pub(crate) struct ProcedureWithSSNRow {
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
    pub ssn: String,
}

/// Internal row type for unreconciled procedure queries with patient info
#[derive(sqlx::FromRow)]
struct UnreconciledProcedureRow {
    procedure_id: String,
    patient_id: String,
    patient_name: Option<String>,
    patient_ssn: Option<String>,
    procedure_date: NaiveDate,
    amount: Option<i64>,
    written_off: bool,
}

impl From<UnreconciledProcedureRow> for UnreconciledProcedure {
    fn from(row: UnreconciledProcedureRow) -> Self {
        UnreconciledProcedure {
            procedure_id: row.procedure_id,
            patient_id: row.patient_id,
            patient_name: row.patient_name,
            patient_ssn: row.patient_ssn,
            procedure_date: row.procedure_date,
            amount: row.amount,
            written_off: row.written_off,
        }
    }
}

/// Internal row type for open-procedure candidate queries (BAS-112)
#[derive(sqlx::FromRow)]
struct OpenProcedureCandidateRow {
    procedure_id: String,
    procedure_date: NaiveDate,
    billed_amount: i64,
    patient_name: Option<String>,
}

impl From<OpenProcedureCandidateRow> for OpenProcedureCandidate {
    fn from(row: OpenProcedureCandidateRow) -> Self {
        OpenProcedureCandidate {
            procedure_id: row.procedure_id,
            procedure_date: row.procedure_date,
            billed_amount: row.billed_amount,
            patient_name: row.patient_name,
        }
    }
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
    }
}

pub struct SqliteProcedureRepository {
    pool: SqlitePool,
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

        tracing::trace!(
            target: BACKEND, procedure_id = %procedure.id,
            patient_id = %procedure.patient_id,
            "Inserting procedure into database (batch)"
        );

        sqlx::query!(
            r#"
                INSERT INTO procedure (id, patient_id, fund_id, procedure_type_id, procedure_date, billed_amount, payment_method, fund_reconciliation_date, confirmed_payment_date, paid_amount, payment_status)
                VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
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
    /// `update_batch` loops over, also used by a unit of work that spans
    /// aggregates (ADR-003).
    pub async fn update_in(
        conn: &mut sqlx::SqliteConnection,
        procedure: &Procedure,
    ) -> anyhow::Result<()> {
        let payment_method_str = procedure.payment_method.as_db_str();
        let payment_status_str = procedure.payment_status.as_db_str();
        // PRO-343, PRO-342B: an update keeps the stored write-off while the
        // procedure still awaits payment, and clears it otherwise; it never sets one.
        let keeps_write_off = procedure.awaits_payment();

        tracing::trace!(
            target: BACKEND,
            procedure_id = %procedure.id,
            "Updating procedure in database"
        );

        sqlx::query!(
            r#"
            UPDATE procedure
            SET patient_id = $1, fund_id = $2, procedure_type_id = $3, procedure_date = $4, billed_amount = $5, payment_method = $6, fund_reconciliation_date = $7, confirmed_payment_date = $8, paid_amount = $9, payment_status = $10,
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
        )
        .execute(conn)
        .await
        .with_context(|| format!("Failed to update procedure {}", procedure.id))?;

        Ok(())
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

#[async_trait::async_trait]
impl ProcedureRepository for SqliteProcedureRepository {
    #[allow(clippy::too_many_arguments)]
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

        tracing::trace!(
            target: BACKEND, procedure_id = %procedure.id,
            patient_id = %procedure.patient_id,
            "Inserting procedure into database"
        );

        sqlx::query!(
            r#"
            INSERT INTO procedure (id, patient_id, fund_id, procedure_type_id, procedure_date, billed_amount, payment_method, fund_reconciliation_date, confirmed_payment_date, paid_amount, payment_status)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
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
            SELECT id, patient_id, fund_id, procedure_type_id, procedure_date AS "procedure_date: NaiveDate", billed_amount, payment_method, fund_reconciliation_date AS "fund_reconciliation_date?: NaiveDate", confirmed_payment_date AS "confirmed_payment_date?: NaiveDate", paid_amount, payment_status, written_off_on AS "written_off_on?: NaiveDate"
            FROM procedure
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
            SELECT id, patient_id, fund_id, procedure_type_id, procedure_date AS "procedure_date: NaiveDate", billed_amount, payment_method, fund_reconciliation_date AS "fund_reconciliation_date?: NaiveDate", confirmed_payment_date AS "confirmed_payment_date?: NaiveDate", paid_amount, payment_status, written_off_on AS "written_off_on?: NaiveDate"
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

        if ids.is_empty() {
            return Ok(Vec::new());
        }

        // sqlx::query_as! macros require static SQL; dynamic IN clauses with variable-length
        // lists cannot be expressed as compile-time macros. QueryBuilder with push_bind is the
        // recommended sqlx approach for this pattern.
        let mut builder = sqlx::QueryBuilder::new(
            "SELECT id, patient_id, fund_id, procedure_type_id, procedure_date, billed_amount,
                    payment_method, fund_reconciliation_date, confirmed_payment_date, paid_amount,
                    payment_status, written_off_on
             FROM procedure WHERE id IN (",
        );
        let mut separated = builder.separated(", ");
        for id in ids {
            separated.push_bind(id);
        }
        separated.push_unseparated(")");

        let rows = builder
            .build_query_as::<ProcedureRow>()
            .fetch_all(&self.pool)
            .await
            .context("Failed to fetch procedures by IDs")?;

        Ok(rows.into_iter().map(Procedure::from).collect())
    }

    async fn read_procedures_by_patient_id(
        &self,
        patient_id: &str,
    ) -> anyhow::Result<Vec<Procedure>> {
        tracing::trace!(target: BACKEND, patient_id = %patient_id, "Fetching procedures by patient_id");

        let rows = sqlx::query_as!(
            ProcedureRow,
            r#"
            SELECT id, patient_id, fund_id, procedure_type_id, procedure_date AS "procedure_date: NaiveDate", billed_amount, payment_method, fund_reconciliation_date AS "fund_reconciliation_date?: NaiveDate", confirmed_payment_date AS "confirmed_payment_date?: NaiveDate", paid_amount, payment_status, written_off_on AS "written_off_on?: NaiveDate"
            FROM procedure
            WHERE patient_id = $1
            "#,
            patient_id,
        )
        .fetch_all(&self.pool)
        .await
        .context("Failed to fetch procedures by patient_id")?;

        Ok(rows.into_iter().map(Procedure::from).collect())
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

    async fn find_procedures_by_ssn_and_date_range(
        &self,
        ssn: &str,
        start_date: NaiveDate,
        end_date: NaiveDate,
    ) -> anyhow::Result<Vec<Procedure>> {
        tracing::trace!(target: BACKEND, start = %start_date, end = %end_date,
                        "Querying procedures by SSN and date range");

        let rows = sqlx::query_as!(
            ProcedureRow,
            r#"
            SELECT hp.id, hp.patient_id, hp.fund_id, hp.procedure_type_id,
                   hp.procedure_date AS "procedure_date: NaiveDate", hp.billed_amount, hp.payment_method, hp.fund_reconciliation_date AS "fund_reconciliation_date?: NaiveDate", hp.confirmed_payment_date AS "confirmed_payment_date?: NaiveDate", hp.paid_amount, hp.payment_status, hp.written_off_on AS "written_off_on?: NaiveDate"
            FROM procedure hp
            JOIN patient p ON hp.patient_id = p.id
            WHERE p.ssn = $1
              AND hp.procedure_date >= $2
              AND hp.procedure_date <= $3
            ORDER BY hp.procedure_date ASC
            "#,
            ssn,
            start_date,
            end_date,
        )
        .fetch_all(&self.pool)
        .await?;

        Ok(rows.into_iter().map(Procedure::from).collect())
    }

    async fn find_procedures_by_ssns_and_date_range_with_ssn(
        &self,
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
                    hp.payment_status, hp.written_off_on, p.ssn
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
        // PDF re-import. The DB code is sourced from `as_db_str` to avoid
        // diverging from the domain serializer.
        separated
            .push_unseparated(")")
            .push_unseparated(" AND hp.procedure_date >= ")
            .push_bind_unseparated(start_date)
            .push_unseparated(" AND hp.procedure_date <= ")
            .push_bind_unseparated(end_date)
            .push_unseparated(" AND hp.payment_status = ")
            .push_bind_unseparated(ProcedureStatus::Created.as_db_str())
            .push_unseparated(" ORDER BY p.ssn, hp.procedure_date ASC");

        let rows = builder
            .build_query_as::<ProcedureWithSSNRow>()
            .fetch_all(&self.pool)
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
                };
                (ssn, Procedure::from(proc_row))
            })
            .collect())
    }

    async fn find_procedure_exact(
        &self,
        patient_id: &str,
        fund_id: Option<&str>,
        procedure_date: NaiveDate,
        billed_amount: i64,
    ) -> anyhow::Result<Option<Procedure>> {
        tracing::trace!(
            target: BACKEND, patient_id = %patient_id,
            fund_id = ?fund_id,
            procedure_date = %procedure_date,
            "Querying for exact procedure match"
        );

        let row = sqlx::query_as!(
            ProcedureRow,
            r#"
            SELECT id, patient_id, fund_id, procedure_type_id, procedure_date AS "procedure_date: NaiveDate", billed_amount, payment_method, fund_reconciliation_date AS "fund_reconciliation_date?: NaiveDate", confirmed_payment_date AS "confirmed_payment_date?: NaiveDate", paid_amount, payment_status, written_off_on AS "written_off_on?: NaiveDate"
            FROM procedure
            WHERE patient_id = $1
              AND fund_id IS $2
              AND procedure_date = $3
              AND billed_amount = $4
            LIMIT 1
            "#,
            patient_id,
            fund_id,
            procedure_date,
            billed_amount,
        )
        .fetch_optional(&self.pool)
        .await?;

        Ok(row.map(Procedure::from))
    }

    async fn update_batch(&self, procedures: Vec<Procedure>) -> anyhow::Result<Vec<Procedure>> {
        let mut tx = self.pool.begin().await?;
        let mut updated_procedures = Vec::new();

        for procedure in procedures {
            Self::update_in(&mut tx, &procedure).await?;
            updated_procedures.push(procedure);
        }

        tx.commit().await?;
        tracing::trace!(
            target: BACKEND, count = updated_procedures.len(),
            "Procedures batch updated successfully"
        );

        Ok(updated_procedures)
    }

    async fn find_unpaid_by_fund(&self, fund_id: &str) -> anyhow::Result<Vec<Procedure>> {
        tracing::debug!(target: BACKEND, fund_id = %fund_id, "Finding unpaid procedures by fund");

        let rows = sqlx::query_as!(
            ProcedureRow,
            r#"
            SELECT hp.id, hp.patient_id, hp.fund_id, hp.procedure_type_id, hp.procedure_date AS "procedure_date: NaiveDate",
                   hp.billed_amount, hp.payment_method, hp.fund_reconciliation_date AS "fund_reconciliation_date?: NaiveDate", hp.confirmed_payment_date AS "confirmed_payment_date?: NaiveDate",
                   hp.paid_amount, hp.payment_status, hp.written_off_on AS "written_off_on?: NaiveDate"
            FROM procedure hp
            WHERE hp.fund_id = $1
              AND hp.payment_status = 'CREATED'
            ORDER BY hp.procedure_date DESC
            "#,
            fund_id
        )
        .fetch_all(&self.pool)
        .await
        .context("Failed to find unpaid procedures by fund")?;

        Ok(rows.into_iter().map(Procedure::from).collect())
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
                   paid_amount, payment_status, written_off_on AS "written_off_on?: NaiveDate"
            FROM "procedure"
            WHERE written_off_on IS NOT NULL
            ORDER BY procedure_date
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

        let rows = sqlx::query_as!(
            UnreconciledProcedureRow,
            r#"
            SELECT p.id AS procedure_id, p.patient_id,
                   pat.name AS patient_name, pat.ssn AS patient_ssn,
                   p.procedure_date AS "procedure_date: NaiveDate", p.billed_amount AS amount,
                   p.written_off_on IS NOT NULL AS "written_off!: bool"
            FROM "procedure" p
            JOIN patient pat ON p.patient_id = pat.id
            WHERE p.procedure_date BETWEEN $1 AND $2
              AND p.payment_status = 'CREATED'
              AND p.id NOT IN (
                  SELECT procedure_id FROM fund_payment_line
              )
            ORDER BY p.procedure_date
            "#,
            start_date,
            end_date
        )
        .fetch_all(&self.pool)
        .await
        .context("Failed to find unreconciled procedures by date range")?;

        Ok(rows.into_iter().map(UnreconciledProcedure::from).collect())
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
            SELECT id, patient_id, fund_id, procedure_type_id, procedure_date AS "procedure_date: NaiveDate", billed_amount, payment_method, fund_reconciliation_date AS "fund_reconciliation_date?: NaiveDate", confirmed_payment_date AS "confirmed_payment_date?: NaiveDate", paid_amount, payment_status, written_off_on AS "written_off_on?: NaiveDate"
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
                   paid_amount, payment_status, written_off_on AS "written_off_on?: NaiveDate"
            FROM "procedure"
            WHERE payment_status = 'CREATED'
              AND procedure_date BETWEEN $1 AND $2
            ORDER BY procedure_date DESC
            "#,
            date_min,
            date_max,
        )
        .fetch_all(&self.pool)
        .await
        .context("Failed to find Created procedures in date range")?;

        Ok(rows.into_iter().map(Procedure::from).collect())
    }

    async fn find_created_by_fund_before_date(
        &self,
        fund_id: &str,
        date: NaiveDate,
    ) -> anyhow::Result<Vec<Procedure>> {
        tracing::debug!(
            target: BACKEND, fund_id = %fund_id,
            date = %date,
            "Finding Created procedures by fund before date (R19)"
        );

        let rows = sqlx::query_as!(
            ProcedureRow,
            r#"
            SELECT id, patient_id, fund_id, procedure_type_id, procedure_date AS "procedure_date: NaiveDate",
                   billed_amount, payment_method, fund_reconciliation_date AS "fund_reconciliation_date?: NaiveDate", confirmed_payment_date AS "confirmed_payment_date?: NaiveDate",
                   paid_amount, payment_status, written_off_on AS "written_off_on?: NaiveDate"
            FROM "procedure"
            WHERE fund_id = $1
              AND payment_status = 'CREATED'
              AND procedure_date <= $2
            ORDER BY procedure_date DESC
            "#,
            fund_id,
            date,
        )
        .fetch_all(&self.pool)
        .await
        .context("Failed to find Created procedures by fund before date")?;

        Ok(rows.into_iter().map(Procedure::from).collect())
    }

    async fn find_open_by_fund_with_patient(
        &self,
        fund_id: &str,
    ) -> anyhow::Result<Vec<OpenProcedureCandidate>> {
        tracing::debug!(target: BACKEND, fund_id = %fund_id, "Finding open procedures by fund (BAS-112)");

        // The anti-join is mandatory: group creation and the status flip are
        // separate, non-atomic writes (same rationale as
        // find_unreconciled_by_date_range).
        let rows = sqlx::query_as!(
            OpenProcedureCandidateRow,
            r#"
            SELECT p.id AS procedure_id,
                   p.procedure_date AS "procedure_date: NaiveDate",
                   p.billed_amount, pat.name AS patient_name
            FROM "procedure" p
            JOIN patient pat ON p.patient_id = pat.id
            WHERE p.fund_id = $1
              AND p.payment_status = 'CREATED'
              AND p.billed_amount > 0
              AND p.id NOT IN (
                  SELECT procedure_id FROM fund_payment_line
              )
            ORDER BY p.procedure_date ASC, p.id ASC
            "#,
            fund_id
        )
        .fetch_all(&self.pool)
        .await
        .context("Failed to find open procedures by fund")?;

        Ok(rows.into_iter().map(OpenProcedureCandidate::from).collect())
    }
}

#[cfg(test)]
#[path = "procedure_tests.rs"]
mod tests;
