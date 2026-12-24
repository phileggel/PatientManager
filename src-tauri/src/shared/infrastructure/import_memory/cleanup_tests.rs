use sqlx::sqlite::SqlitePoolOptions;

use super::*;

async fn remembered() -> SqlitePool {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .expect("in-memory database");
    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .expect("migrations");
    for statement in [
        "INSERT INTO procedure_type (id, name, default_amount) VALUES ('type-live', 'Live', 24000)",
        "INSERT INTO excel_amount_type_mapping (id, amount, procedure_type_id) VALUES
            ('a-live', 1000, 'type-live'), ('a-gone', 2000, 'type-gone'),
            ('a-default', 3000, 'imported-from-excel'), ('a-reserved', 4000, 'import-pdf')",
        "INSERT INTO fund (id, fund_identifier, name) VALUES ('fund-live', '93', 'Live')",
        "INSERT INTO bank_account (id, name) VALUES ('acc', 'Account')",
        "INSERT INTO bank_fund_label_mapping (id, bank_account_id, bank_label, fund_id) VALUES
            ('l-live', 'acc', 'LIVE', 'fund-live'), ('l-gone', 'acc', 'GONE', 'fund-gone'),
            ('l-rejected', 'acc', 'REJECTED', NULL)",
    ] {
        sqlx::query(statement).execute(&pool).await.expect("seed");
    }
    pool
}

async fn ids(pool: &SqlitePool, query: &'static str) -> Vec<String> {
    sqlx::query_scalar(query)
        .fetch_all(pool)
        .await
        .expect("ids")
}

const AMOUNTS: &str = "SELECT id FROM excel_amount_type_mapping ORDER BY id";
const LABELS: &str = "SELECT id FROM bank_fund_label_mapping ORDER BY id";

#[tokio::test]
async fn exi_251_the_amounts_of_a_deleted_type_are_removed() {
    let pool = remembered().await;

    forget_what_names_nothing(&pool).await;

    assert_eq!(
        ids(&pool, AMOUNTS).await,
        ["a-default", "a-live", "a-reserved"]
    );
}

#[tokio::test]
async fn bas_041e_the_labels_of_a_deleted_fund_are_removed() {
    let pool = remembered().await;

    forget_what_names_nothing(&pool).await;

    assert_eq!(ids(&pool, LABELS).await, ["l-live", "l-rejected"]);
}

/// Creates `trigger`, which makes the removals from its table fail until it goes.
async fn refuse_removals(pool: &SqlitePool, trigger: &'static str) {
    sqlx::query(trigger).execute(pool).await.expect("trigger");
}

#[tokio::test]
async fn exi_251a_a_failed_removal_is_tried_again_at_the_next_start() {
    let pool = remembered().await;
    refuse_removals(
        &pool,
        "CREATE TRIGGER refused BEFORE DELETE ON excel_amount_type_mapping
         BEGIN SELECT RAISE(ABORT, 'refused'); END",
    )
    .await;

    forget_what_names_nothing(&pool).await;

    assert!(ids(&pool, AMOUNTS).await.contains(&"a-gone".to_string()));
    assert_eq!(ids(&pool, LABELS).await, ["l-live", "l-rejected"]);

    sqlx::query("DROP TRIGGER refused")
        .execute(&pool)
        .await
        .expect("drop");
    forget_what_names_nothing(&pool).await;
    assert!(!ids(&pool, AMOUNTS).await.contains(&"a-gone".to_string()));
}

#[tokio::test]
async fn bas_041f_a_failed_removal_is_tried_again_at_the_next_start() {
    let pool = remembered().await;
    refuse_removals(
        &pool,
        "CREATE TRIGGER refused BEFORE DELETE ON bank_fund_label_mapping
         BEGIN SELECT RAISE(ABORT, 'refused'); END",
    )
    .await;

    forget_what_names_nothing(&pool).await;

    assert!(ids(&pool, LABELS).await.contains(&"l-gone".to_string()));

    sqlx::query("DROP TRIGGER refused")
        .execute(&pool)
        .await
        .expect("drop");
    forget_what_names_nothing(&pool).await;
    assert!(!ids(&pool, LABELS).await.contains(&"l-gone".to_string()));
}
