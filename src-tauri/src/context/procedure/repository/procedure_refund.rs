use anyhow::Context;
use chrono::NaiveDate;
use sqlx::SqlitePool;

use crate::context::procedure::domain::{
    PaidProcedure, ProcedureRefund, ProcedureRefundRepository, ProcedureStatus,
};

use super::procedure::ProcedureRow;

struct RefundRow {
    id: String,
    source_procedure_id: String,
    refund_procedure_id: String,
    refund_fund_payment_group_id: String,
    refund_bank_transfer_id: Option<String>,
    refund_date: String,
    reason: Option<String>,
    previous_payment_status: String,
}

impl TryFrom<RefundRow> for ProcedureRefund {
    type Error = anyhow::Error;

    fn try_from(r: RefundRow) -> anyhow::Result<Self> {
        let date = NaiveDate::parse_from_str(&r.refund_date, "%Y-%m-%d")
            .with_context(|| format!("Invalid refund_date in DB: {}", r.refund_date))?;
        let status = r
            .previous_payment_status
            .parse::<ProcedureStatus>()
            .map_err(|e| anyhow::anyhow!("Invalid previous_payment_status in DB: '{}'", e))?;
        Ok(ProcedureRefund::restore(
            r.id,
            r.source_procedure_id,
            r.refund_procedure_id,
            r.refund_fund_payment_group_id,
            r.refund_bank_transfer_id,
            date,
            r.reason,
            status,
        ))
    }
}

pub struct SqliteProcedureRefundRepository {
    pool: SqlitePool,
}

impl SqliteProcedureRefundRepository {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    /// The row writer, on the caller's connection: a unit of work calls it (ADR-003).
    pub(crate) async fn insert_in(
        conn: &mut sqlx::SqliteConnection,
        refund: &ProcedureRefund,
    ) -> anyhow::Result<()> {
        let refund_date_str = refund.refund_date.format("%Y-%m-%d").to_string();
        let status_str = refund.previous_payment_status.as_db_str();

        sqlx::query!(
            r#"
            INSERT INTO procedure_refund (
                id,
                source_procedure_id,
                refund_procedure_id,
                refund_fund_payment_group_id,
                refund_bank_transfer_id,
                refund_date,
                reason,
                previous_payment_status
            ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
            "#,
            refund.id,
            refund.source_procedure_id,
            refund.refund_procedure_id,
            refund.refund_fund_payment_group_id,
            refund.refund_bank_transfer_id,
            refund_date_str,
            refund.reason,
            status_str,
        )
        .execute(conn)
        .await
        .context("Failed to insert procedure_refund")?;

        Ok(())
    }

    /// The row writer, on the caller's connection: a unit of work calls it (ADR-003).
    pub(crate) async fn delete_in(
        conn: &mut sqlx::SqliteConnection,
        id: &str,
    ) -> anyhow::Result<()> {
        sqlx::query!(r#"DELETE FROM procedure_refund WHERE id = ?"#, id,)
            .execute(conn)
            .await
            .context("Failed to delete procedure_refund")?;

        Ok(())
    }
}

#[async_trait::async_trait]
impl ProcedureRefundRepository for SqliteProcedureRefundRepository {
    async fn find_by_source_procedure_id(
        &self,
        source_id: &str,
    ) -> anyhow::Result<Option<ProcedureRefund>> {
        sqlx::query_as!(
            RefundRow,
            r#"
            SELECT
                id,
                source_procedure_id,
                refund_procedure_id,
                refund_fund_payment_group_id,
                refund_bank_transfer_id,
                refund_date,
                reason,
                previous_payment_status
            FROM procedure_refund
            WHERE source_procedure_id = $1
            LIMIT 1
            "#,
            source_id,
        )
        .fetch_optional(&self.pool)
        .await
        .context("Failed to find procedure_refund by source_procedure_id")?
        .map(ProcedureRefund::try_from)
        .transpose()
    }

    async fn find_by_refund_procedure_id(
        &self,
        refund_procedure_id: &str,
    ) -> anyhow::Result<Option<ProcedureRefund>> {
        sqlx::query_as!(
            RefundRow,
            r#"
            SELECT
                id,
                source_procedure_id,
                refund_procedure_id,
                refund_fund_payment_group_id,
                refund_bank_transfer_id,
                refund_date,
                reason,
                previous_payment_status
            FROM procedure_refund
            WHERE refund_procedure_id = $1
            LIMIT 1
            "#,
            refund_procedure_id,
        )
        .fetch_optional(&self.pool)
        .await
        .context("Failed to find procedure_refund by refund_procedure_id")?
        .map(ProcedureRefund::try_from)
        .transpose()
    }

    async fn find_by_procedures(&self, ids: &[String]) -> anyhow::Result<Vec<ProcedureRefund>> {
        let ids = serde_json::to_string(ids).context("Failed to list the procedures")?;
        sqlx::query_as!(
            RefundRow,
            r#"
            SELECT
                id,
                source_procedure_id,
                refund_procedure_id,
                refund_fund_payment_group_id,
                refund_bank_transfer_id,
                refund_date,
                reason,
                previous_payment_status
            FROM procedure_refund
            WHERE source_procedure_id IN (SELECT value FROM json_each($1))
               OR refund_procedure_id IN (SELECT value FROM json_each($1))
            "#,
            ids,
        )
        .fetch_all(&self.pool)
        .await
        .context("Failed to find the refunds of procedures")?
        .into_iter()
        .map(ProcedureRefund::try_from)
        .collect()
    }

    async fn find_paid_by_fund(
        &self,
        patient_id: Option<String>,
        first: NaiveDate,
        last: NaiveDate,
    ) -> anyhow::Result<Vec<PaidProcedure>> {
        // The statuses come from the domain (B45): a JSON array, so the query stays checked at compile time.
        let paid = serde_json::to_string(
            &ProcedureStatus::paid_by_fund()
                .map(ProcedureStatus::as_db_str)
                .collect::<Vec<_>>(),
        )
        .context("Failed to list the statuses paid by a fund")?;
        let rows = sqlx::query!(
            r#"
            SELECT p.id, p.patient_id, p.fund_id, p.procedure_type_id,
                   p.procedure_date AS "procedure_date: NaiveDate", p.billed_amount,
                   p.payment_method,
                   p.fund_reconciliation_date AS "fund_reconciliation_date: NaiveDate",
                   p.confirmed_payment_date AS "confirmed_payment_date: NaiveDate",
                   p.paid_amount, p.payment_status,
                   p.written_off_on AS "written_off_on: NaiveDate",
                   p.expected_payment_method,
                   pat.name AS patient_name, pat.ssn AS patient_ssn
            FROM "procedure" p
            JOIN patient pat ON p.patient_id = pat.id
            WHERE p.payment_status IN (SELECT value FROM json_each($1))
              AND (p.patient_id = $2 OR p.procedure_date BETWEEN $3 AND $4)
            ORDER BY p.procedure_date DESC, p.id
            "#,
            paid,
            patient_id,
            first,
            last,
        )
        .fetch_all(&self.pool)
        .await
        .context("Failed to find the procedures paid by a fund")?;

        Ok(rows
            .into_iter()
            .map(|row| PaidProcedure {
                procedure: ProcedureRow {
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
                    payment_status: Some(row.payment_status),
                    written_off_on: row.written_off_on,
                    expected_payment_method: row.expected_payment_method,
                }
                .into(),
                patient_name: row.patient_name,
                patient_ssn: row.patient_ssn,
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

    use super::*;
    use crate::context::procedure::domain::ProcedureRefund;

    async fn setup() -> SqliteProcedureRefundRepository {
        let opts = SqliteConnectOptions::new()
            .in_memory(true)
            .foreign_keys(false);
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(opts)
            .await
            .unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        SqliteProcedureRefundRepository { pool }
    }

    async fn insert(repo: &SqliteProcedureRefundRepository, refund: &ProcedureRefund) {
        let mut conn = repo.pool.acquire().await.unwrap();
        SqliteProcedureRefundRepository::insert_in(&mut conn, refund)
            .await
            .unwrap();
    }

    fn make_refund(source_id: &str, refund_id: &str) -> ProcedureRefund {
        ProcedureRefund::new(
            source_id.to_string(),
            refund_id.to_string(),
            "group-1".to_string(),
            "transfer-1".to_string(),
            "2026-01-15".to_string(),
            None,
            ProcedureStatus::FundPaid,
        )
        .unwrap()
    }

    #[tokio::test]
    async fn create_and_find_by_source_procedure_id() {
        let repo = setup().await;
        let refund = make_refund("src-1", "ref-1");
        insert(&repo, &refund).await;

        let found = repo.find_by_source_procedure_id("src-1").await.unwrap();
        assert!(found.is_some());
        let found = found.unwrap();
        assert_eq!(found.source_procedure_id, "src-1");
        assert_eq!(found.refund_procedure_id, "ref-1");
        assert_eq!(found.previous_payment_status, ProcedureStatus::FundPaid);
    }

    #[tokio::test]
    async fn find_by_source_procedure_id_returns_none_when_absent() {
        let repo = setup().await;
        let found = repo
            .find_by_source_procedure_id("no-such-id")
            .await
            .unwrap();
        assert!(found.is_none());
    }

    #[tokio::test]
    async fn create_and_find_by_refund_procedure_id() {
        let repo = setup().await;
        let refund = make_refund("src-2", "ref-2");
        insert(&repo, &refund).await;

        let found = repo.find_by_refund_procedure_id("ref-2").await.unwrap();
        assert!(found.is_some());
        assert_eq!(found.unwrap().source_procedure_id, "src-2");
    }

    #[tokio::test]
    async fn delete_procedure_refund_removes_record() {
        let repo = setup().await;
        let refund = make_refund("src-3", "ref-3");
        insert(&repo, &refund).await;
        let mut conn = repo.pool.acquire().await.unwrap();
        SqliteProcedureRefundRepository::delete_in(&mut conn, &refund.id)
            .await
            .unwrap();
        drop(conn);

        let found = repo.find_by_source_procedure_id("src-3").await.unwrap();
        assert!(found.is_none());
    }

    #[tokio::test]
    async fn create_stores_reason_when_provided() {
        let repo = setup().await;
        let refund = ProcedureRefund::new(
            "src-5".to_string(),
            "ref-5".to_string(),
            "group-5".to_string(),
            "transfer-5".to_string(),
            "2026-02-01".to_string(),
            Some("Overpayment correction".to_string()),
            ProcedureStatus::Overpaid,
        )
        .unwrap();
        insert(&repo, &refund).await;
        let found = repo
            .find_by_source_procedure_id("src-5")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(found.reason.as_deref(), Some("Overpayment correction"));
        assert_eq!(found.previous_payment_status, ProcedureStatus::Overpaid);
    }

    #[tokio::test]
    async fn find_by_source_procedure_id_propagates_invalid_status() {
        let repo = setup().await;
        // Raw runtime query (not the `query!` macro) to bypass SQLX_OFFLINE compile-time
        // verification: seeding an INVALID variant is exactly what the test needs.
        sqlx::query(
            r#"INSERT INTO procedure_refund (
                id, source_procedure_id, refund_procedure_id,
                refund_fund_payment_group_id, refund_bank_transfer_id,
                refund_date, reason, previous_payment_status
            ) VALUES ('r-1', 's-1', 'rp-1', 'g-1', 't-1', '2026-01-01', NULL, 'BOGUS_VARIANT')"#,
        )
        .execute(&repo.pool)
        .await
        .unwrap();

        let err = repo
            .find_by_source_procedure_id("s-1")
            .await
            .expect_err("expected parse error to propagate");
        assert!(err.to_string().contains("BOGUS_VARIANT"));
    }

    #[tokio::test]
    async fn find_by_refund_procedure_id_propagates_invalid_status() {
        let repo = setup().await;
        sqlx::query(
            r#"INSERT INTO procedure_refund (
                id, source_procedure_id, refund_procedure_id,
                refund_fund_payment_group_id, refund_bank_transfer_id,
                refund_date, reason, previous_payment_status
            ) VALUES ('r-2', 's-2', 'rp-2', 'g-2', 't-2', '2026-01-02', NULL, 'BOGUS_VARIANT')"#,
        )
        .execute(&repo.pool)
        .await
        .unwrap();

        let err = repo
            .find_by_refund_procedure_id("rp-2")
            .await
            .expect_err("expected parse error to propagate");
        assert!(err.to_string().contains("BOGUS_VARIANT"));
    }

    fn ids(of: &[&str]) -> Vec<String> {
        of.iter().map(|id| id.to_string()).collect()
    }

    fn sorted(mut found: Vec<String>) -> Vec<String> {
        found.sort();
        found
    }

    #[tokio::test]
    async fn find_by_procedures_gives_the_refund_of_either_side_and_none_for_no_id() {
        let repo = setup().await;
        for (source, line) in [("src-1", "ref-1"), ("src-2", "ref-2"), ("src-3", "ref-3")] {
            insert(&repo, &make_refund(source, line)).await;
        }

        let found = repo
            .find_by_procedures(&ids(&["src-1", "ref-2", "other"]))
            .await
            .unwrap();
        let none = repo.find_by_procedures(&[]).await.unwrap();

        let found = found.into_iter().map(|r| r.source_procedure_id).collect();
        assert_eq!(sorted(found), ["src-1", "src-2"]);
        assert!(none.is_empty());
    }

    async fn seed_procedure(
        repo: &SqliteProcedureRefundRepository,
        id: &str,
        patient: &str,
        date: &str,
        status: ProcedureStatus,
    ) {
        sqlx::query(
            "INSERT OR IGNORE INTO patient (id, is_anonymous, name, ssn) VALUES (?, 0, ?, NULL)",
        )
        .bind(patient)
        .bind(format!("Name of {patient}"))
        .execute(&repo.pool)
        .await
        .unwrap();
        sqlx::query(
            r#"INSERT INTO "procedure" (id, patient_id, fund_id, procedure_type_id, procedure_date, billed_amount, payment_method, paid_amount, payment_status)
               VALUES (?, ?, 'fund-1', 'type-1', ?, 50000, 'NONE', 50000, ?)"#,
        )
        .bind(id)
        .bind(patient)
        .bind(date)
        .bind(status.as_db_str())
        .execute(&repo.pool)
        .await
        .unwrap();
    }

    async fn paid_ids(
        repo: &SqliteProcedureRefundRepository,
        patient: Option<&str>,
    ) -> Vec<String> {
        let day = |d| NaiveDate::from_ymd_opt(2026, 3, d).unwrap();
        repo.find_paid_by_fund(patient.map(str::to_string), day(1), day(31))
            .await
            .unwrap()
            .into_iter()
            .map(|paid| paid.procedure.id)
            .collect()
    }

    /// REF-251, REF-252 — the latest first, then by id.
    #[tokio::test]
    async fn find_paid_by_fund_gives_the_patients_at_any_date_and_anyones_of_the_window() {
        use ProcedureStatus::{Created, FundPaid, ImportFundPaid, PartiallyFundPaid};
        let repo = setup().await;
        for (id, patient, date, status) in [
            ("old-own", "ana", "2025-01-10", FundPaid),
            ("old-other", "ben", "2025-01-10", FundPaid),
            ("first-day", "ben", "2026-03-01", PartiallyFundPaid),
            ("last-day", "ben", "2026-03-31", ImportFundPaid),
            ("after", "ben", "2026-04-01", FundPaid),
            ("unpaid", "ana", "2026-03-10", Created),
        ] {
            seed_procedure(&repo, id, patient, date, status).await;
        }

        let of_ana = paid_ids(&repo, Some("ana")).await;
        let of_nobody = paid_ids(&repo, None).await;

        assert_eq!(of_ana, ["last-day", "first-day", "old-own"]);
        assert_eq!(of_nobody, ["last-day", "first-day"]);
    }

    #[tokio::test]
    async fn find_paid_by_fund_names_the_patient() {
        let repo = setup().await;
        seed_procedure(&repo, "p-1", "ana", "2026-03-10", ProcedureStatus::FundPaid).await;
        let day = NaiveDate::from_ymd_opt(2026, 3, 10).unwrap();

        let found = repo.find_paid_by_fund(None, day, day).await.unwrap();

        assert_eq!(found[0].patient_name.as_deref(), Some("Name of ana"));
        assert_eq!(found[0].patient_ssn, None);
    }
}
