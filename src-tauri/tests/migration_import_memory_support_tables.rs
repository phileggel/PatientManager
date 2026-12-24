//! Upgrade test for migration 20261224_import_memory_support_tables.sql (#652).

use sqlx::migrate::Migration;
use sqlx::sqlite::SqlitePoolOptions;
use sqlx::SqlitePool;

const VERSION: i64 = 20261224;

fn migrations() -> Vec<Migration> {
    sqlx::migrate!("./migrations").iter().cloned().collect()
}

async fn pool_before_the_migration() -> SqlitePool {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect(":memory:")
        .await
        .expect("in-memory SQLite pool");
    sqlx::query("PRAGMA foreign_keys = OFF")
        .execute(&pool)
        .await
        .expect("foreign keys off");
    for migration in migrations().iter().filter(|m| m.version < VERSION) {
        sqlx::raw_sql(migration.sql.clone())
            .execute(&pool)
            .await
            .unwrap_or_else(|e| panic!("migration {}: {e}", migration.version));
    }
    pool
}

async fn run_the_migration(pool: &SqlitePool) {
    let migration = migrations()
        .into_iter()
        .find(|m| m.version == VERSION)
        .expect("the migration exists");
    sqlx::raw_sql(migration.sql.clone())
        .execute(pool)
        .await
        .expect("the migration runs");
}

async fn seed(pool: &SqlitePool, statements: &[&'static str]) {
    for statement in statements {
        sqlx::query(*statement).execute(pool).await.expect("seed");
    }
}

async fn ids(pool: &SqlitePool, query: &'static str) -> Vec<String> {
    sqlx::query_scalar(query)
        .fetch_all(pool)
        .await
        .expect("read ids")
}

#[tokio::test]
async fn test_652_the_labels_keep_every_row_and_name_no_other_table() {
    let pool = pool_before_the_migration().await;
    seed(
        &pool,
        &[
            "INSERT INTO bank_account (id, name) VALUES ('acc', 'Account')",
            "INSERT INTO bank_fund_label_mapping (id, bank_account_id, bank_label, fund_id) VALUES ('l-fund', 'acc', 'CPAM', 'fund')",
            "INSERT INTO bank_fund_label_mapping (id, bank_account_id, bank_label, fund_id) VALUES ('l-rejected', 'acc', 'CHARGES', NULL)",
        ],
    )
    .await;

    run_the_migration(&pool).await;

    let rows: Vec<(String, String, String, Option<String>)> = sqlx::query_as(
        "SELECT id, bank_account_id, bank_label, fund_id FROM bank_fund_label_mapping ORDER BY id",
    )
    .fetch_all(&pool)
    .await
    .expect("read labels");
    assert_eq!(
        rows,
        [
            ("l-fund", "acc", "CPAM", Some("fund")),
            ("l-rejected", "acc", "CHARGES", None),
        ]
        .map(|(id, account, label, fund)| (
            id.to_string(),
            account.to_string(),
            label.to_string(),
            fund.map(String::from)
        ))
    );
    let parents = ids(
        &pool,
        "SELECT \"table\" FROM pragma_foreign_key_list('bank_fund_label_mapping')",
    )
    .await;
    assert!(parents.is_empty(), "{parents:?}");
    let triggers = ids(
        &pool,
        "SELECT name FROM sqlite_master WHERE type = 'trigger'",
    )
    .await;
    assert!(triggers.is_empty(), "{triggers:?}");
}

/// ADR-009 — one label per account, as before.
#[tokio::test]
async fn test_652_a_label_stays_unique_in_its_account() {
    let pool = pool_before_the_migration().await;

    run_the_migration(&pool).await;

    let insert = "INSERT INTO bank_fund_label_mapping (id, bank_account_id, bank_label) VALUES (?, 'acc', 'CPAM')";
    sqlx::query(insert)
        .bind("l-1")
        .execute(&pool)
        .await
        .expect("the first label");
    assert!(sqlx::query(insert)
        .bind("l-2")
        .execute(&pool)
        .await
        .is_err());
}
