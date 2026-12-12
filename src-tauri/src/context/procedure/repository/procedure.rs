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
pub struct ProcedureWithSSNRow {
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

    async fn has_blocking_procedures_in_month(&self, month: &str) -> anyhow::Result<bool> {
        let pattern = format!("{month}-%");
        // The statuses come from the domain (B45): a JSON array, so the query stays checked at compile time.
        let blocking = serde_json::to_string(
            &ProcedureStatus::blocking()
                .map(ProcedureStatus::as_db_str)
                .collect::<Vec<_>>(),
        )
        .context("Failed to list the blocking statuses")?;
        let count = sqlx::query_scalar!(
            r#"
            SELECT COUNT(*) FROM procedure
            WHERE procedure_date LIKE ?
              AND (
                  payment_status IN (SELECT value FROM json_each(?))
                  OR id IN (SELECT procedure_id FROM fund_payment_line)
                  OR id IN (SELECT procedure_id FROM bank_transfer_procedure_link)
                  OR id IN (SELECT source_procedure_id FROM procedure_refund)
                  OR id IN (SELECT refund_procedure_id FROM procedure_refund)
              )
            "#,
            pattern,
            blocking
        )
        .fetch_one(&self.pool)
        .await
        .context("Failed to check blocking procedures in month")?;

        Ok(count > 0)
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
mod tests {
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

    use super::*;

    async fn setup() -> SqliteProcedureRepository {
        let opts = SqliteConnectOptions::new()
            .in_memory(true)
            .foreign_keys(false);
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(opts)
            .await
            .unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        SqliteProcedureRepository { pool }
    }

    /// Parse an ISO `YYYY-MM-DD` literal into `NaiveDate`. Test-only helper to keep
    /// inline fixtures readable now that the repo trait takes `NaiveDate`.
    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn make_procedure(
        patient_id: &str,
        procedure_type_id: &str,
        date: &str,
    ) -> anyhow::Result<Procedure> {
        Procedure::new(
            patient_id.to_string(),
            None,
            procedure_type_id.to_string(),
            d(date),
            10000,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::Created,
        )
        .map_err(Into::into)
    }

    #[tokio::test]
    async fn create_and_read_procedure() {
        let repo = setup().await;
        let p = make_procedure("patient-1", "type-1", "2026-01-15").unwrap();
        let created = repo
            .create_procedure(
                p.patient_id.clone(),
                p.fund_id.clone(),
                p.procedure_type_id.clone(),
                d("2026-01-15"),
                p.billed_amount,
                p.payment_method,
                None,
                None,
                p.paid_amount,
                p.payment_status,
            )
            .await
            .unwrap();

        let found = repo.read_procedure(&created.id).await.unwrap();
        assert!(found.is_some());
        assert_eq!(found.unwrap().patient_id, "patient-1");
    }

    #[tokio::test]
    async fn read_procedure_returns_none_for_unknown_id() {
        let repo = setup().await;
        let found = repo.read_procedure("no-such-id").await.unwrap();
        assert!(found.is_none());
    }

    #[tokio::test]
    async fn read_all_procedures_returns_created_records() {
        let repo = setup().await;
        repo.create_procedure(
            "p1".to_string(),
            None,
            "t1".to_string(),
            d("2026-01-01"),
            0,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::Created,
        )
        .await
        .unwrap();
        repo.create_procedure(
            "p2".to_string(),
            None,
            "t1".to_string(),
            d("2026-01-02"),
            0,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::Created,
        )
        .await
        .unwrap();
        let all = repo.read_all_procedures().await.unwrap();
        assert_eq!(all.len(), 2);
    }

    async fn created_procedure(repo: &SqliteProcedureRepository) -> Procedure {
        repo.create_procedure(
            "p1".to_string(),
            None,
            "t1".to_string(),
            d("2026-01-01"),
            0,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::Created,
        )
        .await
        .unwrap()
    }

    async fn rows_with_id(repo: &SqliteProcedureRepository, id: &str) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM procedure WHERE id = ?")
            .bind(id)
            .fetch_one(&repo.pool)
            .await
            .unwrap()
    }

    /// PRO-030 — a delete removes the row itself, not a flag.
    #[tokio::test]
    async fn test_588_delete_procedure_really_deletes() {
        let repo = setup().await;
        let created = created_procedure(&repo).await;

        let deleted = repo.delete_procedure(&created.id).await.unwrap();

        assert!(deleted);
        assert_eq!(rows_with_id(&repo, &created.id).await, 0);
    }

    /// PRO-030 — a procedure a payment line, a bank link or a procedure refund still
    /// refers to is not deleted, whatever its status.
    #[tokio::test]
    async fn test_588_delete_procedure_refused_while_referred_to() {
        for reference in [
            "INSERT INTO fund_payment_line (id, fund_payment_group_id, procedure_id) VALUES ('ref', 'g', ?)",
            "INSERT INTO bank_transfer_procedure_link (id, bank_transfer_id, procedure_id) VALUES ('ref', 't', ?)",
            "INSERT INTO procedure_refund (id, source_procedure_id, refund_procedure_id, refund_fund_payment_group_id, refund_bank_transfer_id, refund_date, previous_payment_status) VALUES ('ref', ?, 'other', 'g', 't', '2026-01-20', 'CREATED')",
            "INSERT INTO procedure_refund (id, source_procedure_id, refund_procedure_id, refund_fund_payment_group_id, refund_bank_transfer_id, refund_date, previous_payment_status) VALUES ('ref', 'other', ?, 'g', 't', '2026-01-20', 'CREATED')",
        ] {
            let repo = setup().await;
            let created = created_procedure(&repo).await;
            sqlx::query(reference)
                .bind(&created.id)
                .execute(&repo.pool)
                .await
                .unwrap();
            // The application's pool enforces them (shared/infrastructure/db.rs).
            sqlx::query("PRAGMA foreign_keys = ON")
                .execute(&repo.pool)
                .await
                .unwrap();

            let deleted = repo.delete_procedure(&created.id).await.unwrap();

            assert!(!deleted, "{reference}");

            assert_eq!(rows_with_id(&repo, &created.id).await, 1, "{reference}");
        }
    }

    #[tokio::test]
    async fn update_procedure_persists_changes() {
        let repo = setup().await;
        let created = repo
            .create_procedure(
                "p1".to_string(),
                None,
                "t1".to_string(),
                d("2026-01-01"),
                5000,
                PaymentMethod::None,
                None,
                None,
                None,
                ProcedureStatus::Created,
            )
            .await
            .unwrap();
        let updated = Procedure::restore(
            created.id.clone(),
            "p1".to_string(),
            None,
            "t1".to_string(),
            created.procedure_date,
            9999,
            PaymentMethod::Cash,
            None,
            None,
            None,
            ProcedureStatus::DirectlyPaid,
        );
        repo.update_procedure(updated).await.unwrap();
        let found = repo.read_procedure(&created.id).await.unwrap().unwrap();
        assert_eq!(found.billed_amount, 9999);
        assert_eq!(found.payment_status, ProcedureStatus::DirectlyPaid);
    }

    #[tokio::test]
    async fn has_blocking_procedures_in_month_returns_false_when_none() {
        let repo = setup().await;
        let result = repo
            .has_blocking_procedures_in_month("2026-01")
            .await
            .unwrap();
        assert!(!result);
    }

    #[tokio::test]
    async fn has_blocking_procedures_in_month_returns_true_when_reconciled() {
        let repo = setup().await;
        let created = repo
            .create_procedure(
                "p1".to_string(),
                None,
                "t1".to_string(),
                d("2026-01-10"),
                0,
                PaymentMethod::None,
                None,
                None,
                None,
                ProcedureStatus::Reconciled,
            )
            .await
            .unwrap();
        // Update to reconciled status
        let updated = Procedure::restore(
            created.id.clone(),
            "p1".to_string(),
            None,
            "t1".to_string(),
            created.procedure_date,
            0,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::Reconciled,
        );
        repo.update_procedure(updated).await.unwrap();
        let result = repo
            .has_blocking_procedures_in_month("2026-01")
            .await
            .unwrap();
        assert!(result);
    }

    /// EXI-160: a month is blocked by every status `is_blocking` accepts, and by no other.
    #[tokio::test]
    async fn debt_031_a_month_is_blocked_by_every_blocking_status_and_no_other() {
        for status in ProcedureStatus::ALL {
            let repo = setup().await;
            repo.create_procedure(
                "p1".to_string(),
                None,
                "t1".to_string(),
                d("2026-01-10"),
                0,
                PaymentMethod::None,
                None,
                None,
                None,
                status,
            )
            .await
            .unwrap();

            let blocked = repo
                .has_blocking_procedures_in_month("2026-01")
                .await
                .unwrap();
            assert_eq!(blocked, status.is_blocking(), "{status:?}");
        }
    }

    /// EXI-161 (#621): a bank entry or a procedure refund naming a `CREATED`
    /// procedure blocks its month.
    #[tokio::test]
    async fn test_621_exi_161_a_bank_entry_or_a_refund_record_blocks_the_month() {
        for link in [
            "INSERT INTO bank_transfer_procedure_link (id, bank_transfer_id, procedure_id) VALUES ('l1', 't1', 'proc-1')",
            "INSERT INTO procedure_refund (id, source_procedure_id, refund_procedure_id, refund_fund_payment_group_id, refund_bank_transfer_id, refund_date, previous_payment_status) VALUES ('r1', 'proc-1', 'other', 'g1', 't1', '2026-01-20', 'CREATED')",
            "INSERT INTO procedure_refund (id, source_procedure_id, refund_procedure_id, refund_fund_payment_group_id, refund_bank_transfer_id, refund_date, previous_payment_status) VALUES ('r1', 'other', 'proc-1', 'g1', 't1', '2026-01-20', 'CREATED')",
        ] {
            let repo = setup().await;
            let created = repo
                .create_procedure(
                    "p1".to_string(),
                    None,
                    "t1".to_string(),
                    d("2026-01-10"),
                    0,
                    PaymentMethod::None,
                    None,
                    None,
                    None,
                    ProcedureStatus::Created,
                )
                .await
                .unwrap();
            sqlx::query("UPDATE \"procedure\" SET id = 'proc-1' WHERE id = ?")
                .bind(&created.id)
                .execute(&repo.pool)
                .await
                .unwrap();
            sqlx::query(link).execute(&repo.pool).await.unwrap();

            let blocked = repo
                .has_blocking_procedures_in_month("2026-01")
                .await
                .unwrap();
            assert!(blocked, "{link}");
        }
    }

    #[tokio::test]
    async fn delete_by_month_in_removes_all() {
        let repo = setup().await;
        repo.create_procedure(
            "p1".to_string(),
            None,
            "t1".to_string(),
            d("2026-02-05"),
            0,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::Created,
        )
        .await
        .unwrap();
        repo.create_procedure(
            "p2".to_string(),
            None,
            "t1".to_string(),
            d("2026-02-15"),
            0,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::Created,
        )
        .await
        .unwrap();
        let mut conn = repo.pool.acquire().await.unwrap();
        let deleted = SqliteProcedureRepository::delete_by_month_in(&mut conn, "2026-02")
            .await
            .expect("the month is deleted");
        drop(conn);
        assert_eq!(deleted, 2);
        assert!(repo.read_all_procedures().await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn find_created_in_date_range_returns_matching() {
        let repo = setup().await;
        repo.create_procedure(
            "p1".to_string(),
            None,
            "t1".to_string(),
            d("2026-03-05"),
            0,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::Created,
        )
        .await
        .unwrap();
        repo.create_procedure(
            "p2".to_string(),
            None,
            "t1".to_string(),
            d("2026-04-01"),
            0,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::Created,
        )
        .await
        .unwrap();
        let result = repo
            .find_created_in_date_range(d("2026-03-01"), d("2026-03-31"))
            .await
            .unwrap();
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].patient_id, "p1");
    }

    #[tokio::test]
    async fn read_procedures_by_ids_returns_subset() {
        let repo = setup().await;
        let c1 = repo
            .create_procedure(
                "p1".to_string(),
                None,
                "t1".to_string(),
                d("2026-01-01"),
                0,
                PaymentMethod::None,
                None,
                None,
                None,
                ProcedureStatus::Created,
            )
            .await
            .unwrap();
        let c2 = repo
            .create_procedure(
                "p2".to_string(),
                None,
                "t1".to_string(),
                d("2026-01-02"),
                0,
                PaymentMethod::None,
                None,
                None,
                None,
                ProcedureStatus::Created,
            )
            .await
            .unwrap();
        repo.create_procedure(
            "p3".to_string(),
            None,
            "t1".to_string(),
            d("2026-01-03"),
            0,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::Created,
        )
        .await
        .unwrap();
        let found = repo
            .read_procedures_by_ids(&[c1.id.clone(), c2.id.clone()])
            .await
            .unwrap();
        assert_eq!(found.len(), 2);
    }

    async fn seed_patient(pool: &sqlx::SqlitePool, id: &str, ssn: &str) {
        sqlx::query!(
            "INSERT INTO patient (id, is_anonymous, ssn) VALUES (?, 0, ?)",
            id,
            ssn
        )
        .execute(pool)
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn read_procedures_by_patient_id_returns_matching() {
        let repo = setup().await;
        repo.create_procedure(
            "p1".into(),
            None,
            "t1".into(),
            d("2026-01-01"),
            0,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::Created,
        )
        .await
        .unwrap();
        repo.create_procedure(
            "p2".into(),
            None,
            "t1".into(),
            d("2026-01-02"),
            0,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::Created,
        )
        .await
        .unwrap();
        let result = repo.read_procedures_by_patient_id("p1").await.unwrap();
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].patient_id, "p1");
    }

    #[tokio::test]
    async fn update_batch_updates_multiple_in_transaction() {
        let repo = setup().await;
        let c1 = repo
            .create_procedure(
                "p1".into(),
                None,
                "t1".into(),
                d("2026-01-10"),
                1000,
                PaymentMethod::None,
                None,
                None,
                None,
                ProcedureStatus::Created,
            )
            .await
            .unwrap();
        let c2 = repo
            .create_procedure(
                "p2".into(),
                None,
                "t1".into(),
                d("2026-01-11"),
                2000,
                PaymentMethod::None,
                None,
                None,
                None,
                ProcedureStatus::Created,
            )
            .await
            .unwrap();

        let u1 = Procedure::restore(
            c1.id.clone(),
            "p1".into(),
            None,
            "t1".into(),
            c1.procedure_date,
            9999,
            PaymentMethod::Cash,
            None,
            None,
            None,
            ProcedureStatus::DirectlyPaid,
        );
        let u2 = Procedure::restore(
            c2.id.clone(),
            "p2".into(),
            None,
            "t1".into(),
            c2.procedure_date,
            8888,
            PaymentMethod::Check,
            None,
            None,
            None,
            ProcedureStatus::FundPaid,
        );

        let updated = repo.update_batch(vec![u1, u2]).await.unwrap();
        assert_eq!(updated.len(), 2);

        let r1 = repo.read_procedure(&c1.id).await.unwrap().unwrap();
        assert_eq!(r1.billed_amount, 9999);
        assert_eq!(r1.payment_method, PaymentMethod::Cash);
        let r2 = repo.read_procedure(&c2.id).await.unwrap().unwrap();
        assert_eq!(r2.payment_status, ProcedureStatus::FundPaid);
        assert_eq!(r2.payment_method, PaymentMethod::Check);
    }

    #[tokio::test]
    async fn find_procedures_by_ssn_and_date_range_returns_matching() {
        let repo = setup().await;
        seed_patient(&repo.pool, "patient-1", "123456789012").await;
        repo.create_procedure(
            "patient-1".into(),
            None,
            "t1".into(),
            d("2026-03-10"),
            5000,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::Created,
        )
        .await
        .unwrap();
        repo.create_procedure(
            "patient-1".into(),
            None,
            "t1".into(),
            d("2026-05-01"),
            5000,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::Created,
        )
        .await
        .unwrap();

        let result = repo
            .find_procedures_by_ssn_and_date_range("123456789012", d("2026-03-01"), d("2026-03-31"))
            .await
            .unwrap();
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].patient_id, "patient-1");
    }

    #[tokio::test]
    async fn find_procedures_by_ssns_and_date_range_with_ssn_returns_ssn_field() {
        let repo = setup().await;
        seed_patient(&repo.pool, "patient-1", "333333333333").await;
        repo.create_procedure(
            "patient-1".into(),
            None,
            "t1".into(),
            d("2026-04-10"),
            3000,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::Created,
        )
        .await
        .unwrap();

        let ssns = vec!["333333333333".to_string()];
        let result = repo
            .find_procedures_by_ssns_and_date_range_with_ssn(
                &ssns,
                d("2026-04-01"),
                d("2026-04-30"),
            )
            .await
            .unwrap();
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0, "333333333333");
        assert_eq!(result[0].1.patient_id, "patient-1");
    }

    #[tokio::test]
    async fn find_procedures_by_ssns_and_date_range_with_ssn_empty_returns_empty() {
        let repo = setup().await;
        let result = repo
            .find_procedures_by_ssns_and_date_range_with_ssn(&[], d("2026-01-01"), d("2026-12-31"))
            .await
            .unwrap();
        assert!(result.is_empty());
    }

    #[tokio::test]
    async fn find_procedures_by_ssns_and_date_range_with_ssn_excludes_already_reconciled() {
        let repo = setup().await;
        seed_patient(&repo.pool, "patient-1", "444444444444").await;
        repo.create_procedure(
            "patient-1".into(),
            None,
            "t1".into(),
            d("2026-04-10"),
            3000,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::Created,
        )
        .await
        .unwrap();
        repo.create_procedure(
            "patient-1".into(),
            None,
            "t1".into(),
            d("2026-04-15"),
            5000,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::Reconciled,
        )
        .await
        .unwrap();
        repo.create_procedure(
            "patient-1".into(),
            None,
            "t1".into(),
            d("2026-04-20"),
            7000,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::PartiallyReconciled,
        )
        .await
        .unwrap();

        let ssns = vec!["444444444444".to_string()];
        let result = repo
            .find_procedures_by_ssns_and_date_range_with_ssn(
                &ssns,
                d("2026-04-01"),
                d("2026-04-30"),
            )
            .await
            .unwrap();

        assert_eq!(result.len(), 1, "only the Created procedure should match");
        assert_eq!(result[0].1.billed_amount, 3000);
    }

    #[tokio::test]
    async fn find_procedure_exact_returns_match() {
        let repo = setup().await;
        let created = repo
            .create_procedure(
                "p1".into(),
                Some("fund-1".into()),
                "t1".into(),
                d("2026-01-15"),
                7500,
                PaymentMethod::None,
                None,
                None,
                None,
                ProcedureStatus::Created,
            )
            .await
            .unwrap();

        let result = repo
            .find_procedure_exact("p1", Some("fund-1"), d("2026-01-15"), 7500)
            .await
            .unwrap();
        assert!(result.is_some());
        assert_eq!(result.unwrap().id, created.id);
    }

    #[tokio::test]
    async fn find_procedure_exact_returns_none_when_no_match() {
        let repo = setup().await;
        let result = repo
            .find_procedure_exact("p1", None, d("2026-01-15"), 9999)
            .await
            .unwrap();
        assert!(result.is_none());
    }

    #[tokio::test]
    async fn find_unpaid_by_fund_returns_created_with_fund() {
        let repo = setup().await;
        // Created with fund → should appear
        repo.create_procedure(
            "p1".into(),
            Some("fund-1".into()),
            "t1".into(),
            d("2026-01-10"),
            5000,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::Created,
        )
        .await
        .unwrap();
        // Created without fund → should NOT appear
        repo.create_procedure(
            "p2".into(),
            None,
            "t1".into(),
            d("2026-01-11"),
            5000,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::Created,
        )
        .await
        .unwrap();

        let result = repo.find_unpaid_by_fund("fund-1").await.unwrap();
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].patient_id, "p1");
    }

    #[tokio::test]
    async fn find_unreconciled_by_date_range_returns_created_not_in_group() {
        let repo = setup().await;
        seed_patient(&repo.pool, "patient-1", "444444444444").await;
        let created = repo
            .create_procedure(
                "patient-1".into(),
                None,
                "t1".into(),
                d("2026-02-10"),
                1000,
                PaymentMethod::None,
                None,
                None,
                None,
                ProcedureStatus::Created,
            )
            .await
            .unwrap();

        let result = repo
            .find_unreconciled_by_date_range(d("2026-02-01"), d("2026-02-28"))
            .await
            .unwrap();
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].procedure_id, created.id);
        assert_eq!(result[0].patient_ssn, Some("444444444444".to_string()));
    }

    /// A `Created` procedure of `date`, billed 100,00 €, stored.
    async fn created(repo: &SqliteProcedureRepository, date: &str) -> Procedure {
        repo.create_procedure(
            "patient-1".into(),
            None,
            "t1".into(),
            d(date),
            100_000,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::Created,
        )
        .await
        .unwrap()
    }

    /// `created`, then written off and stored.
    async fn written_off(repo: &SqliteProcedureRepository, date: &str) -> Procedure {
        let written_off = created(repo, date)
            .await
            .write_off(d("2026-12-12"))
            .unwrap();
        assert!(repo.update_write_off(&written_off).await.unwrap());
        written_off
    }

    async fn stored(repo: &SqliteProcedureRepository, id: &str) -> Procedure {
        repo.read_procedure(id).await.unwrap().expect("stored")
    }

    #[tokio::test]
    async fn pro_340_pro_341_the_write_off_is_stored_and_undone() {
        let repo = setup().await;
        let procedure = written_off(&repo, "2026-06-10").await;

        let read = stored(&repo, &procedure.id).await;
        assert_eq!(read.written_off_on(), Some(d("2026-12-12")));
        repo.update_write_off(&read.undo_write_off().unwrap())
            .await
            .unwrap();
        let undone = stored(&repo, &procedure.id).await;

        assert_eq!(undone.written_off_on(), None);
    }

    #[tokio::test]
    async fn pro_340_a_write_off_of_a_procedure_gone_stores_nothing() {
        let repo = setup().await;
        let procedure = created(&repo, "2026-06-10").await;
        repo.delete_procedure(&procedure.id).await.unwrap();

        let written_off = procedure.write_off(d("2026-12-12")).unwrap();
        let stored = repo.update_write_off(&written_off).await.unwrap();

        assert!(!stored);
    }

    #[tokio::test]
    async fn pro_343_an_update_keeps_the_write_off_while_it_holds_and_clears_it_after() {
        let repo = setup().await;
        let procedure = written_off(&repo, "2026-06-10").await;

        // PRO-343B, PRO-343Ba: a partial payment leaves it unpaid — still written off.
        let mut partial = stored(&repo, &procedure.id).await;
        partial.payment_status = ProcedureStatus::PartiallyReconciled;
        partial.paid_amount = Some(60_000);
        repo.update_batch(vec![partial.clone()]).await.unwrap();
        assert_eq!(
            stored(&repo, &procedure.id).await.written_off_on(),
            Some(d("2026-12-12"))
        );

        // PRO-343Bb: « Partiellement réglé », its transfer deleted — back to
        // partially reconciled, still awaited, still written off.
        let mut fund_paid = partial.clone();
        fund_paid.payment_status = ProcedureStatus::PartiallyFundPaid;
        repo.update_procedure(fund_paid).await.unwrap();
        repo.update_procedure(partial.clone()).await.unwrap();
        assert_eq!(
            stored(&repo, &procedure.id).await.written_off_on(),
            Some(d("2026-12-12")),
            "PRO-343Bb"
        );

        // PRO-343a: paid in full — cleared in the same write.
        let mut paid = partial;
        paid.payment_status = ProcedureStatus::Reconciled;
        paid.paid_amount = Some(100_000);
        repo.update_procedure(paid.clone()).await.unwrap();
        assert_eq!(stored(&repo, &procedure.id).await.written_off_on(), None);

        // PRO-343A: the payment removed, the write-off does not come back.
        let reverted = paid.clear_payment_info().revert_direct_payment();
        let reverted = reverted.with_stored_write_off(Some(d("2026-12-12")));
        repo.update_procedure(reverted).await.unwrap();
        assert_eq!(stored(&repo, &procedure.id).await.written_off_on(), None);
    }

    #[tokio::test]
    async fn pro_344_the_written_off_procedures_whatever_their_month_by_date() {
        let repo = setup().await;
        let september = written_off(&repo, "2026-09-03").await;
        let june = written_off(&repo, "2026-06-10").await;
        created(&repo, "2026-07-01").await;

        let ids: Vec<String> = repo
            .find_written_off()
            .await
            .unwrap()
            .into_iter()
            .map(|p| p.id)
            .collect();

        assert_eq!(ids, vec![june.id, september.id]);
    }

    #[tokio::test]
    async fn fpa_500_fpa_160_a_written_off_procedure_is_read_flagged() {
        let repo = setup().await;
        seed_patient(&repo.pool, "patient-1", "444444444444").await;
        let written_off = written_off(&repo, "2026-09-10").await;
        let open = created(&repo, "2026-09-11").await;

        let read: Vec<(String, bool)> = repo
            .find_unreconciled_by_date_range(d("2026-09-01"), d("2026-09-30"))
            .await
            .unwrap()
            .into_iter()
            .map(|p| (p.procedure_id, p.written_off))
            .collect();

        // FPA-160 keeps it as a candidate (PRO-342A); the FPA-500 report drops it (FPA-500a).
        assert_eq!(read, vec![(written_off.id, true), (open.id, false)]);
    }

    #[tokio::test]
    async fn find_created_by_fund_before_date_returns_matching() {
        let repo = setup().await;
        // Created with fund-1, within date range
        repo.create_procedure(
            "p1".into(),
            Some("fund-1".into()),
            "t1".into(),
            d("2026-01-10"),
            1000,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::Created,
        )
        .await
        .unwrap();
        // Created with fund-1, after cutoff → should not appear
        repo.create_procedure(
            "p2".into(),
            Some("fund-1".into()),
            "t1".into(),
            d("2026-03-01"),
            2000,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::Created,
        )
        .await
        .unwrap();
        // Created with different fund → should not appear
        repo.create_procedure(
            "p3".into(),
            Some("fund-2".into()),
            "t1".into(),
            d("2026-01-15"),
            3000,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::Created,
        )
        .await
        .unwrap();

        let result = repo
            .find_created_by_fund_before_date("fund-1", d("2026-02-01"))
            .await
            .unwrap();
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].patient_id, "p1");
    }

    #[tokio::test]
    async fn payment_method_roundtrip_all_variants() {
        let repo = setup().await;
        let methods = vec![
            PaymentMethod::Cash,
            PaymentMethod::Check,
            PaymentMethod::BankCard,
            PaymentMethod::BankTransfer,
        ];
        for method in methods {
            let created = repo
                .create_procedure(
                    "p1".into(),
                    None,
                    "t1".into(),
                    d("2026-01-15"),
                    1000,
                    method,
                    None,
                    None,
                    None,
                    ProcedureStatus::Created,
                )
                .await
                .unwrap();
            let found = repo.read_procedure(&created.id).await.unwrap().unwrap();
            assert_eq!(found.payment_method, method);
            repo.delete_procedure(&created.id).await.unwrap();
        }
    }

    // =========================================================================
    // find_open_by_fund_with_patient (BAS-112, plan decisions D1/D2)
    // =========================================================================

    /// Seeds a patient row WITH a display name (unlike `seed_patient`, which
    /// leaves `name` NULL) — needed to assert the patient-name JOIN.
    async fn seed_named_patient(pool: &sqlx::SqlitePool, id: &str, name: &str) {
        sqlx::query!(
            "INSERT INTO patient (id, is_anonymous, name) VALUES (?, 0, ?)",
            id,
            name
        )
        .execute(pool)
        .await
        .unwrap();
    }

    // D1 — the predicate: fund_id matches, payment_status == CREATED,
    // billed_amount > 0. Wrong fund, non-CREATED and zero-billed
    // procedures are all excluded; the patient name resolves via the JOIN.
    #[tokio::test]
    async fn find_open_by_fund_with_patient_matches_the_d1_predicate() {
        let repo = setup().await;
        seed_named_patient(&repo.pool, "patient-1", "Jean Dupont").await;

        let eligible = repo
            .create_procedure(
                "patient-1".into(),
                Some("fund-1".into()),
                "t1".into(),
                d("2026-01-10"),
                50_000,
                PaymentMethod::None,
                None,
                None,
                None,
                ProcedureStatus::Created,
            )
            .await
            .unwrap();

        // Wrong fund — excluded.
        repo.create_procedure(
            "patient-1".into(),
            Some("fund-2".into()),
            "t1".into(),
            d("2026-01-11"),
            50_000,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::Created,
        )
        .await
        .unwrap();

        // Not CREATED (already reconciled) — excluded.
        repo.create_procedure(
            "patient-1".into(),
            Some("fund-1".into()),
            "t1".into(),
            d("2026-01-12"),
            50_000,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::Reconciled,
        )
        .await
        .unwrap();

        // Zero billed amount — excluded.
        repo.create_procedure(
            "patient-1".into(),
            Some("fund-1".into()),
            "t1".into(),
            d("2026-01-13"),
            0,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::Created,
        )
        .await
        .unwrap();

        let result = repo.find_open_by_fund_with_patient("fund-1").await.unwrap();

        assert_eq!(
            result.len(),
            1,
            "only the fund-1/CREATED/billed>0 row qualifies (D1)"
        );
        assert_eq!(result[0].procedure_id, eligible.id);
        assert_eq!(result[0].billed_amount, 50_000);
        assert_eq!(result[0].patient_name, Some("Jean Dupont".to_string()));
    }

    // D1 anti-join — a CREATED procedure of the right fund with billed > 0 is
    // still excluded once it belongs to a fund_payment_line: the
    // anti-join is mandatory because group creation and the status flip are
    // separate, non-atomic writes (same rationale as
    // find_unreconciled_by_date_range).
    #[tokio::test]
    async fn find_open_by_fund_with_patient_excludes_procedure_already_in_a_group_line() {
        let repo = setup().await;
        seed_named_patient(&repo.pool, "patient-1", "Jean Dupont").await;

        let grouped = repo
            .create_procedure(
                "patient-1".into(),
                Some("fund-1".into()),
                "t1".into(),
                d("2026-01-10"),
                50_000,
                PaymentMethod::None,
                None,
                None,
                None,
                ProcedureStatus::Created,
            )
            .await
            .unwrap();

        sqlx::query!(
            "INSERT INTO fund_payment_group (id, fund_id, payment_date, total_amount) VALUES (?, ?, ?, ?)",
            "grp-1",
            "fund-1",
            "2026-01-05",
            50_000
        )
        .execute(&repo.pool)
        .await
        .unwrap();
        sqlx::query!(
            "INSERT INTO fund_payment_line (id, fund_payment_group_id, procedure_id) VALUES (?, ?, ?)",
            "line-1",
            "grp-1",
            grouped.id
        )
        .execute(&repo.pool)
        .await
        .unwrap();

        let result = repo.find_open_by_fund_with_patient("fund-1").await.unwrap();

        assert!(
            result.is_empty(),
            "a procedure already referenced by a fund_payment_line must be excluded (D1 anti-join)"
        );
    }

    // BAS-112 — ordered oldest procedure_date first, id tiebreak on equal dates.
    #[tokio::test]
    async fn find_open_by_fund_with_patient_orders_oldest_first_with_id_tiebreak() {
        let repo = setup().await;
        seed_named_patient(&repo.pool, "patient-1", "Jean Dupont").await;

        let earliest = repo
            .create_procedure(
                "patient-1".into(),
                Some("fund-1".into()),
                "t1".into(),
                d("2026-01-05"),
                10_000,
                PaymentMethod::None,
                None,
                None,
                None,
                ProcedureStatus::Created,
            )
            .await
            .unwrap();
        let same_date_a = repo
            .create_procedure(
                "patient-1".into(),
                Some("fund-1".into()),
                "t1".into(),
                d("2026-01-10"),
                20_000,
                PaymentMethod::None,
                None,
                None,
                None,
                ProcedureStatus::Created,
            )
            .await
            .unwrap();
        let same_date_b = repo
            .create_procedure(
                "patient-1".into(),
                Some("fund-1".into()),
                "t1".into(),
                d("2026-01-10"),
                30_000,
                PaymentMethod::None,
                None,
                None,
                None,
                ProcedureStatus::Created,
            )
            .await
            .unwrap();

        let mut same_date_ids = [same_date_a.id.clone(), same_date_b.id.clone()];
        same_date_ids.sort();

        let result = repo.find_open_by_fund_with_patient("fund-1").await.unwrap();
        let ids: Vec<String> = result.iter().map(|c| c.procedure_id.clone()).collect();

        assert_eq!(
            ids,
            vec![
                earliest.id.clone(),
                same_date_ids[0].clone(),
                same_date_ids[1].clone()
            ],
            "oldest procedure_date first; id ascending as the tiebreak (BAS-112)"
        );
    }
}
