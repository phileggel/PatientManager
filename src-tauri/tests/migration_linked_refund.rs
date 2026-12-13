//! Upgrade test for migration 20261213_linked_refund.sql (REF-250, #600).
//!
//! The database is brought to the migration before this one and given a refund as
//! an installed application holds it; the migration keeps it as it is and accepts a
//! refund with no bank entry after it.

use sqlx::migrate::Migration;
use sqlx::sqlite::SqlitePoolOptions;
use sqlx::SqlitePool;

const VERSION: i64 = 20261213;

fn migrations() -> Vec<Migration> {
    sqlx::migrate!("./migrations").iter().cloned().collect()
}

/// A pool at the schema just before this migration, foreign keys off: the
/// fixture holds only the refund itself.
async fn pool_before_the_migration() -> anyhow::Result<SqlitePool> {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect(":memory:")
        .await?;
    sqlx::query("PRAGMA foreign_keys = OFF")
        .execute(&pool)
        .await?;
    for migration in migrations().iter().filter(|m| m.version < VERSION) {
        sqlx::raw_sql(migration.sql.clone()).execute(&pool).await?;
    }
    Ok(pool)
}

async fn insert(pool: &SqlitePool, id: &str, entry: Option<&str>) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO procedure_refund (id, source_procedure_id, refund_procedure_id,
            refund_fund_payment_group_id, refund_bank_transfer_id, refund_date, reason,
            previous_payment_status)
         VALUES (?, 'source', 'refund', 'group', ?, '2026-02-01', 'Indu', 'FUND_PAYED')",
    )
    .bind(id)
    .bind(entry)
    .execute(pool)
    .await
    .map(|_| ())
}

type Row = (
    String,
    String,
    String,
    String,
    Option<String>,
    String,
    Option<String>,
    String,
);

async fn rows(pool: &SqlitePool) -> sqlx::Result<Vec<Row>> {
    sqlx::query_as(
        "SELECT id, source_procedure_id, refund_procedure_id, refund_fund_payment_group_id,
                refund_bank_transfer_id, refund_date, reason, previous_payment_status
         FROM procedure_refund ORDER BY id",
    )
    .fetch_all(pool)
    .await
}

async fn indexes(pool: &SqlitePool) -> sqlx::Result<Vec<String>> {
    sqlx::query_scalar(
        "SELECT name FROM sqlite_master
         WHERE type = 'index' AND tbl_name = 'procedure_refund' AND sql IS NOT NULL ORDER BY name",
    )
    .fetch_all(pool)
    .await
}

#[tokio::test]
async fn ref_250_the_refunds_are_kept_and_the_bank_entry_becomes_optional() -> anyhow::Result<()> {
    let pool = pool_before_the_migration().await?;
    insert(&pool, "by-card", Some("entry")).await?;
    assert!(insert(&pool, "linked", None).await.is_err());
    let rows_before = rows(&pool).await?;

    let migration = migrations()
        .into_iter()
        .find(|m| m.version == VERSION)
        .expect("the migration exists");
    sqlx::raw_sql(migration.sql.clone()).execute(&pool).await?;

    assert_eq!(rows(&pool).await?, rows_before);
    assert_eq!(
        indexes(&pool).await?,
        [
            "idx_procedure_refund_bank_transfer",
            "idx_procedure_refund_group",
            "idx_procedure_refund_refund_procedure",
            "idx_procedure_refund_source",
        ]
    );
    insert(&pool, "linked", None).await?;
    assert_eq!(rows(&pool).await?.len(), 2);
    Ok(())
}
