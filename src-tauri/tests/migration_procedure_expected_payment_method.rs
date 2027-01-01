//! Upgrade test for migration 20270101_procedure_expected_payment_method.sql (PRO-222, #1282).

use sqlx::migrate::Migration;
use sqlx::sqlite::SqlitePoolOptions;
use sqlx::SqlitePool;

const VERSION: i64 = 20270101;

fn migrations() -> Vec<Migration> {
    sqlx::migrate!("./migrations").iter().cloned().collect()
}

async fn pool_before_the_migration() -> anyhow::Result<SqlitePool> {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect(":memory:")
        .await?;
    for migration in migrations().iter().filter(|m| m.version < VERSION) {
        sqlx::raw_sql(migration.sql.clone()).execute(&pool).await?;
    }
    sqlx::raw_sql(
        "INSERT INTO patient (id, is_anonymous) VALUES ('patient-1', 0);
         INSERT INTO procedure_type (id, name, default_amount) VALUES ('type-1', 'Visite', 50000);",
    )
    .execute(&pool)
    .await?;
    Ok(pool)
}

async fn run_the_migration(pool: &SqlitePool) -> anyhow::Result<()> {
    let migrations = migrations();
    let migration =
        (migrations.iter().find(|m| m.version == VERSION)).expect("the migration exists");
    sqlx::raw_sql(migration.sql.clone()).execute(pool).await?;
    Ok(())
}

#[tokio::test]
async fn pro_222_an_upgrade_gives_a_fund_but_to_a_procedure_a_direct_payment_settled(
) -> anyhow::Result<()> {
    let pool = pool_before_the_migration().await?;
    let recorded = [
        ("unpaid", "CREATED", None, "FUND"),
        ("no status", "NONE", None, "FUND"),
        ("by a fund", "FUND_PAYED", Some("BANK_TRANSFER"), "FUND"),
        (
            "imported cash",
            "IMPORT_DIRECTLY_PAYED",
            Some("CASH"),
            "FUND",
        ),
        ("by cheque", "DIRECTLY_PAYED", Some("CHECK"), "CHECK"),
        ("by card", "DIRECTLY_PAYED", Some("BANK_CARD"), "BANK_CARD"),
        ("in cash", "DIRECTLY_PAYED", Some("CASH"), "CASH"),
        ("no method", "DIRECTLY_PAYED", None, "FUND"),
    ];
    for (id, status, method, _) in recorded {
        sqlx::query(
            r#"INSERT INTO "procedure" (id, patient_id, procedure_type_id, procedure_date,
                 billed_amount, payment_status, payment_method)
               VALUES (?, 'patient-1', 'type-1', '2026-11-10', 50000, ?, ?)"#,
        )
        .bind(id)
        .bind(status)
        .bind(method)
        .execute(&pool)
        .await?;
    }

    run_the_migration(&pool).await?;

    for (id, _, _, expected) in recorded {
        let stored: String =
            sqlx::query_scalar(r#"SELECT expected_payment_method FROM "procedure" WHERE id = ?"#)
                .bind(id)
                .fetch_one(&pool)
                .await?;
        assert_eq!(stored, expected, "{id}");
    }
    Ok(())
}

/// The column takes the four methods alone.
#[tokio::test]
async fn pro_221_no_other_method_is_stored() -> anyhow::Result<()> {
    let pool = pool_before_the_migration().await?;
    run_the_migration(&pool).await?;

    let stored = sqlx::query(
        r#"INSERT INTO "procedure" (id, patient_id, procedure_type_id, procedure_date,
             billed_amount, payment_status, expected_payment_method)
           VALUES ('wire', 'patient-1', 'type-1', '2026-11-10', 50000, 'CREATED', 'BANK_TRANSFER')"#,
    )
    .execute(&pool)
    .await;

    assert!(stored.is_err());
    Ok(())
}
