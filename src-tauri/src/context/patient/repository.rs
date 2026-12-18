use anyhow::Context;
use sqlx::SqlitePool;

use crate::context::patient::*;
use crate::shared::logger::BACKEND;
use chrono::NaiveDate;

/// Internal row type for patient database mapping
#[derive(sqlx::FromRow)]
pub struct PatientRow {
    pub id: String,
    pub is_anonymous: i64,
    pub name: Option<String>,
    pub ssn: Option<String>,
    pub latest_procedure_type: Option<String>,
    pub latest_fund: Option<String>,
    pub latest_date: Option<NaiveDate>,
    pub latest_procedure_amount: Option<i64>,
}

// Conversion function from row type to domain object
impl From<PatientRow> for Patient {
    fn from(row: PatientRow) -> Self {
        Patient::restore(
            row.id,
            row.is_anonymous != 0,
            row.name,
            row.ssn,
            row.latest_procedure_type,
            row.latest_fund,
            row.latest_date,
            row.latest_procedure_amount,
        )
    }
}

/// PatientRepository trait defines the contract for patient data access
#[cfg_attr(test, mockall::automock)]
#[async_trait::async_trait]
pub trait PatientRepository: Send + Sync {
    async fn create_patient(&self, patient: Patient) -> anyhow::Result<Patient>;
    async fn read_all_patients(&self) -> anyhow::Result<Vec<Patient>>;
    async fn read_patient(&self, id: &str) -> anyhow::Result<Option<Patient>>;
    /// The patients of these ids, in no order; an unknown id is left out.
    async fn read_patients_by_ids(&self, ids: &[String]) -> anyhow::Result<Vec<Patient>>;
    async fn update_patient(&self, patient: Patient) -> anyhow::Result<Patient>;
    async fn find_patient_by_ssn(&self, ssn: &str) -> anyhow::Result<Option<Patient>>;
    /// The patients holding any of these SSNs, in one query (BE-28).
    async fn find_patients_by_ssns(&self, ssns: &[String]) -> anyhow::Result<Vec<Patient>>;
    /// Look up a patient whose name matches case-insensitively.
    /// When multiple rows match, a row with a non-empty SSN wins over a row
    /// without one; remaining ties resolve via DB iteration order. Used by
    /// excel-import (EXI-080) to dedup rows that arrive without an SSN.
    async fn find_patient_by_name(&self, name: &str) -> anyhow::Result<Option<Patient>>;
    /// PDU-030 — the pairs of patients the user declared different people,
    /// smaller identifier first.
    async fn read_duplicate_dismissals(&self) -> anyhow::Result<Vec<(String, String)>>;
    /// PDU-030, PDU-031 — record a dismissal; a pair already dismissed is left as is.
    async fn save_duplicate_dismissal(&self, first_id: &str, second_id: &str)
        -> anyhow::Result<()>;
}

pub struct SqlitePatientRepository {
    pool: SqlitePool,
}

impl SqlitePatientRepository {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

impl SqlitePatientRepository {
    /// Insert one patient on a connection the caller owns — the write behind
    /// `create_patient`, also used by a unit of work (ADR-003).
    pub async fn insert_in(
        conn: &mut sqlx::SqliteConnection,
        patient: &Patient,
    ) -> anyhow::Result<()> {
        tracing::trace!(target: BACKEND, patient_id = %patient.id, "Inserting patient into database");

        sqlx::query!(
            r#"
            INSERT INTO patient (id, is_anonymous, name, ssn, latest_procedure_type, latest_fund, latest_date, latest_procedure_amount)
            VALUES ($1, $2, $3, $4, NULL, NULL, NULL, NULL)
            "#,
            patient.id,
            patient.is_anonymous,
            patient.name,
            patient.ssn,
        )
        .execute(conn)
        .await
        .context("Failed to insert a patient")?;

        Ok(())
    }

    /// Update one patient on a connection the caller owns — the write behind
    /// `update_patient`, also used by a unit of work (ADR-003).
    pub async fn update_in(
        conn: &mut sqlx::SqliteConnection,
        patient: &Patient,
    ) -> anyhow::Result<()> {
        let patient_id = &patient.id;
        tracing::trace!(target: BACKEND, patient_id = %patient_id, "Updating patient in database");

        let written = sqlx::query!(
            r#"
            UPDATE patient
            SET
                is_anonymous = $2,
                name = $3,
                ssn = $4,
                latest_procedure_type = $5,
                latest_fund = $6,
                latest_date = $7,
                latest_procedure_amount = $8
            WHERE id = $1
            "#,
            patient_id,
            patient.is_anonymous,
            patient.name,
            patient.ssn,
            patient.latest_procedure_type,
            patient.latest_fund,
            patient.latest_date,
            patient.latest_procedure_amount,
        )
        .execute(conn)
        .await
        .with_context(|| format!("Failed to update patient {}", patient_id))?;

        crate::shared::uow::ensure_row_reached(&written, "patient", patient_id)
    }

    /// PDU-026 — remove the dismissals that involve a patient, on a connection
    /// the caller owns (a unit of work, ADR-003).
    pub async fn delete_duplicate_dismissals_of_in(
        conn: &mut sqlx::SqliteConnection,
        patient_id: &str,
    ) -> anyhow::Result<()> {
        sqlx::query!(
            r#"DELETE FROM patient_duplicate_dismissal WHERE patient_a_id = $1 OR patient_b_id = $1"#,
            patient_id,
        )
        .execute(conn)
        .await
        .with_context(|| "Failed to delete duplicate dismissals")?;
        Ok(())
    }

    /// Whether the patient is stored, on a connection the caller owns (ADR-003).
    pub async fn exists_in(conn: &mut sqlx::SqliteConnection, id: &str) -> anyhow::Result<bool> {
        let found = sqlx::query_scalar!(
            r#"SELECT EXISTS (SELECT 1 FROM patient WHERE id = ?) AS "found!: bool""#,
            id,
        )
        .fetch_one(conn)
        .await
        .context("Failed to look the patient up")?;
        Ok(found)
    }

    /// Delete one patient on a connection the caller owns — the write of a unit of
    /// work (ADR-003, PRO-297, PDU-021). False when a procedure or a duplicate
    /// dismissal still names it (PRO-296, the foreign keys refuse), or no row matched.
    pub async fn delete_in(conn: &mut sqlx::SqliteConnection, id: &str) -> anyhow::Result<bool> {
        tracing::trace!(target: BACKEND, patient_id = %id, "Deleting patient from database");

        match sqlx::query!("DELETE FROM patient WHERE id = ?", id)
            .execute(conn)
            .await
        {
            Ok(result) => Ok(result.rows_affected() > 0),
            Err(sqlx::Error::Database(e)) if e.is_foreign_key_violation() => Ok(false),
            Err(e) => Err(e).with_context(|| format!("Failed to delete patient {id}")),
        }
    }

    /// PRO-280 — every patient whose latest procedure type is `procedure_type_id`
    /// loses that default and its date, on a connection the caller owns (ADR-003).
    pub async fn clear_procedure_type_defaults_in(
        conn: &mut sqlx::SqliteConnection,
        procedure_type_id: &str,
    ) -> anyhow::Result<()> {
        sqlx::query!(
            r#"UPDATE patient SET latest_procedure_type = NULL, latest_date = NULL WHERE latest_procedure_type = ?"#,
            procedure_type_id,
        )
        .execute(conn)
        .await
        .context("Failed to clear the patients' procedure type default")?;
        Ok(())
    }

    /// PRO-290 — every patient whose latest fund is `fund_id` loses that
    /// default, on a connection the caller owns (ADR-003).
    pub async fn clear_fund_defaults_in(
        conn: &mut sqlx::SqliteConnection,
        fund_id: &str,
    ) -> anyhow::Result<()> {
        sqlx::query!(
            r#"UPDATE patient SET latest_fund = NULL WHERE latest_fund = ?"#,
            fund_id,
        )
        .execute(conn)
        .await
        .context("Failed to clear the patients' fund default")?;
        Ok(())
    }
}

#[async_trait::async_trait]
impl PatientRepository for SqlitePatientRepository {
    async fn create_patient(&self, patient: Patient) -> anyhow::Result<Patient> {
        let mut conn = self
            .pool
            .acquire()
            .await
            .context("Failed to acquire a connection")?;
        Self::insert_in(&mut conn, &patient).await?;

        tracing::trace!(target: BACKEND, patient_id = %patient.id, "Patient inserted successfully");

        Ok(Patient::restore(
            patient.id,
            patient.is_anonymous,
            patient.name,
            patient.ssn,
            None,
            None,
            None,
            None,
        ))
    }

    async fn read_all_patients(&self) -> anyhow::Result<Vec<Patient>> {
        tracing::trace!(target: BACKEND, "Fetching all patients from database");

        let rows = sqlx::query_as!(
            PatientRow,
            r#"
            SELECT id, is_anonymous, name, ssn, latest_procedure_type, latest_fund, latest_date AS "latest_date?: NaiveDate", latest_procedure_amount
            FROM patient
            "#,
        )
        .fetch_all(&self.pool)
        .await?;

        Ok(rows.into_iter().map(Patient::from).collect())
    }

    async fn read_patient(&self, patient_id: &str) -> anyhow::Result<Option<Patient>> {
        tracing::trace!(target: BACKEND, patient_id = %patient_id, "Fetching patient from database");

        let row = sqlx::query_as!(
            PatientRow,
            r#"
            SELECT id, is_anonymous, name, ssn, latest_procedure_type, latest_fund, latest_date AS "latest_date?: NaiveDate", latest_procedure_amount
            FROM patient
            WHERE id = $1
            "#,
            patient_id,
        )
        .fetch_optional(&self.pool)
        .await?;

        Ok(row.map(Patient::from))
    }

    async fn read_patients_by_ids(&self, ids: &[String]) -> anyhow::Result<Vec<Patient>> {
        let ids = serde_json::to_string(ids).context("Failed to encode the patient ids")?;
        let rows = sqlx::query_as!(
            PatientRow,
            r#"
            SELECT id, is_anonymous, name, ssn, latest_procedure_type, latest_fund, latest_date AS "latest_date?: NaiveDate", latest_procedure_amount
            FROM patient
            WHERE id IN (SELECT value FROM json_each($1))
            "#,
            ids,
        )
        .fetch_all(&self.pool)
        .await
        .context("Failed to read patients by their ids")?;

        Ok(rows.into_iter().map(Patient::from).collect())
    }

    async fn update_patient(&self, patient: Patient) -> anyhow::Result<Patient> {
        let mut conn = self
            .pool
            .acquire()
            .await
            .with_context(|| "Failed to acquire a connection to update a patient")?;
        Self::update_in(&mut conn, &patient).await?;
        Ok(patient)
    }

    async fn find_patient_by_ssn(&self, ssn: &str) -> anyhow::Result<Option<Patient>> {
        tracing::trace!(target: BACKEND, "Fetching patient by SSN from database");

        let row = sqlx::query_as!(
            PatientRow,
            r#"
            SELECT id, is_anonymous, name, ssn, latest_procedure_type, latest_fund, latest_date AS "latest_date?: NaiveDate", latest_procedure_amount
            FROM patient
            WHERE ssn = $1
            "#,
            ssn,
        )
        .fetch_optional(&self.pool)
        .await?;

        Ok(row.map(Patient::from))
    }

    async fn find_patients_by_ssns(&self, ssns: &[String]) -> anyhow::Result<Vec<Patient>> {
        let ssns = serde_json::to_string(ssns).context("Failed to encode the SSNs")?;
        let rows = sqlx::query_as!(
            PatientRow,
            r#"
            SELECT id, is_anonymous, name, ssn, latest_procedure_type, latest_fund, latest_date AS "latest_date?: NaiveDate", latest_procedure_amount
            FROM patient
            WHERE ssn IN (SELECT value FROM json_each($1))
            "#,
            ssns,
        )
        .fetch_all(&self.pool)
        .await
        .context("Failed to read patients by their SSNs")?;

        Ok(rows.into_iter().map(Patient::from).collect())
    }

    async fn find_patient_by_name(&self, name: &str) -> anyhow::Result<Option<Patient>> {
        tracing::trace!(target: BACKEND, "Fetching patient by name from database");

        // SQLite's built-in LOWER() folds only ASCII; Rust's to_lowercase()
        // is Unicode-aware. Comparing in Rust keeps name dedup symmetric
        // with the parsing-time fold in excel_import/parser.rs (EXI-080).
        let needle = name.to_lowercase();

        let rows = sqlx::query_as!(
            PatientRow,
            r#"
            SELECT id, is_anonymous, name, ssn, latest_procedure_type, latest_fund, latest_date AS "latest_date?: NaiveDate", latest_procedure_amount
            FROM patient
            ORDER BY (ssn IS NULL OR ssn = '') ASC
            "#,
        )
        .fetch_all(&self.pool)
        .await?;

        let row = rows
            .into_iter()
            .find(|r| r.name.as_ref().is_some_and(|n| n.to_lowercase() == needle));

        Ok(row.map(Patient::from))
    }

    async fn read_duplicate_dismissals(&self) -> anyhow::Result<Vec<(String, String)>> {
        let rows = sqlx::query!(
            r#"SELECT patient_a_id AS "a!", patient_b_id AS "b!" FROM patient_duplicate_dismissal"#
        )
        .fetch_all(&self.pool)
        .await
        .with_context(|| "Failed to read duplicate dismissals")?;
        Ok(rows.into_iter().map(|row| (row.a, row.b)).collect())
    }

    async fn save_duplicate_dismissal(
        &self,
        first_id: &str,
        second_id: &str,
    ) -> anyhow::Result<()> {
        // A pair has no direction: stored once, smaller identifier first.
        let (a, b) = if first_id <= second_id {
            (first_id, second_id)
        } else {
            (second_id, first_id)
        };
        let id = uuid::Uuid::new_v4().to_string();
        sqlx::query!(
            r#"
            INSERT INTO patient_duplicate_dismissal (id, patient_a_id, patient_b_id)
            VALUES ($1, $2, $3)
            ON CONFLICT (patient_a_id, patient_b_id) DO NOTHING
            "#,
            id,
            a,
            b,
        )
        .execute(&self.pool)
        .await
        .with_context(|| "Failed to save a duplicate dismissal")?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "repository_tests.rs"]
mod tests;
