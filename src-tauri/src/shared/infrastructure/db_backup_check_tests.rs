use super::*;
use crate::shared::db_backup::stage_import;
use crate::shared::Database;
use flate2::{write::GzEncoder, Compression};
use std::fs::File;
use std::io::Write;
use tempfile::TempDir;

/// The migration history as sqlx creates it.
const HISTORY: &str = "CREATE TABLE _sqlx_migrations (version BIGINT PRIMARY KEY, \
     description TEXT NOT NULL, installed_on TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP, success BOOLEAN NOT NULL, \
     checksum BLOB NOT NULL, execution_time BIGINT NOT NULL)";

/// A database file with the first `count` migrations applied and recorded, as the version of
/// the application that had only those would have left it.
async fn database_after(count: usize) -> (TempDir, SqliteConnection) {
    let dir = tempfile::tempdir().unwrap();
    let mut conn = SqliteConnectOptions::new()
        .filename(dir.path().join("backup.db"))
        .create_if_missing(true)
        .foreign_keys(false)
        .connect()
        .await
        .unwrap();
    sqlx::raw_sql(HISTORY).execute(&mut conn).await.unwrap();
    for migration in sqlx::migrate!("./migrations").iter().take(count) {
        sqlx::raw_sql(migration.sql.clone())
            .execute(&mut conn)
            .await
            .unwrap();
        sqlx::query("INSERT INTO _sqlx_migrations VALUES (?, ?, 0, 1, ?, 0)")
            .bind(migration.version)
            .bind(&*migration.description)
            .bind(&migration.checksum[..])
            .execute(&mut conn)
            .await
            .unwrap();
    }
    (dir, conn)
}

fn all_migrations() -> usize {
    sqlx::migrate!("./migrations").iter().count()
}

/// Whether today's database, changed by `sql`, is refused as no usable backup.
async fn refused_after(sql: &'static str) -> bool {
    let (dir, mut conn) = database_after(all_migrations()).await;
    sqlx::raw_sql(sql).execute(&mut conn).await.unwrap();
    conn.close().await.unwrap();
    is_refused(validate(&dir.path().join("backup.db")).await)
}

fn is_refused(result: Result<(), DbBackupFailure>) -> bool {
    matches!(result, Err(DbBackupFailure::Unusable))
}

#[tokio::test]
async fn dbb_s2_the_backup_of_every_earlier_version_is_accepted() {
    for count in 1..=all_migrations() {
        let (dir, conn) = database_after(count).await;
        conn.close().await.unwrap();
        let checked = validate(&dir.path().join("backup.db")).await;
        assert!(checked.is_ok(), "after {count} migrations: {checked:?}");
    }
}

/// The April backup of the scenario: staged, started on, its rows found again.
#[tokio::test]
async fn dbb_s2_an_old_backup_is_restored_with_its_procedures() {
    let april = sqlx::migrate!("./migrations")
        .iter()
        .filter(|migration| migration.version < 20260501)
        .count();
    let (old, mut conn) = database_after(april).await;
    sqlx::raw_sql(
        "INSERT INTO fund (id, fund_identifier, name) VALUES ('F1', 'f1', 'Fund 1');
         INSERT INTO patient (id, is_anonymous) VALUES ('P1', 0);
         WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 312)
         INSERT INTO procedure (id, patient_id, fund_id, procedure_type_id, procedure_date)
         SELECT 'PR' || i, 'P1', 'F1', 'import-pdf', '2026-04-01' FROM n;",
    )
    .execute(&mut conn)
    .await
    .unwrap();
    conn.close().await.unwrap();
    let picked = old.path().join("backup.db.gz");
    let mut gzip = GzEncoder::new(File::create(&picked).unwrap(), Compression::default());
    let database = std::fs::read(old.path().join("backup.db")).unwrap();
    gzip.write_all(&database).unwrap();
    gzip.finish().unwrap();

    let app = tempfile::tempdir().unwrap();
    let live = Database::new(app.path().to_path_buf(), false)
        .await
        .unwrap();
    stage_import(&live, picked.to_str().unwrap()).await.unwrap();
    live.get_pool().close().await;

    let restarted = Database::new(app.path().to_path_buf(), false)
        .await
        .unwrap();
    let procedures: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM procedure")
        .fetch_one(restarted.get_pool())
        .await
        .unwrap();
    assert_eq!(procedures, 312);
}

#[tokio::test]
async fn dbb_s1_the_database_of_another_application_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("backup.db");
    let mut conn = SqliteConnectOptions::new()
        .filename(&path)
        .create_if_missing(true)
        .connect()
        .await
        .unwrap();
    sqlx::raw_sql("CREATE TABLE invoice (id INTEGER PRIMARY KEY)")
        .execute(&mut conn)
        .await
        .unwrap();
    conn.close().await.unwrap();

    assert!(is_refused(validate(&path).await));
}

#[tokio::test]
async fn dbb_010_a_missing_or_empty_migration_history_is_refused() {
    assert!(refused_after("DROP TABLE _sqlx_migrations").await);
    assert!(refused_after("DELETE FROM _sqlx_migrations").await);
    assert!(refused_after("UPDATE _sqlx_migrations SET success = 0").await);
    assert!(refused_after("ALTER TABLE _sqlx_migrations DROP COLUMN checksum").await);
}

#[tokio::test]
async fn dbb_010_each_missing_table_is_refused() {
    for drop in [
        "DROP TABLE patient",
        "DROP TABLE fund",
        "DROP TABLE procedure_type",
        "DROP TABLE procedure",
        "DROP TABLE fund_payment_group",
        "DROP TABLE fund_payment_line",
        "DROP TABLE bank_account",
        "DROP TABLE bank_transfer",
        "DROP TABLE bank_fund_label_mapping",
    ] {
        assert!(refused_after(drop).await, "{drop}");
    }
}

#[tokio::test]
async fn dbb_011_a_view_is_refused() {
    assert!(refused_after("CREATE VIEW patients AS SELECT id FROM patient").await);
}

#[tokio::test]
async fn dbb_s3_an_added_trigger_is_refused() {
    assert!(
        refused_after("CREATE TRIGGER extra AFTER INSERT ON patient BEGIN DELETE FROM fund; END")
            .await
    );
}

#[tokio::test]
async fn dbb_011_our_trigger_doing_something_else_is_refused() {
    assert!(
        refused_after(
            "DROP TRIGGER trg_bank_account_delete_labels;
             CREATE TRIGGER trg_bank_account_delete_labels BEFORE DELETE ON bank_account
             BEGIN DELETE FROM patient; END",
        )
        .await
    );
}

/// SQLite reads a non-breaking space as part of a name, not as a space.
#[tokio::test]
async fn dbb_011_our_trigger_with_a_non_breaking_space_is_refused() {
    assert!(
        refused_after(
            "DROP TRIGGER trg_bank_account_delete_labels;
             CREATE TRIGGER trg_bank_account_delete_labels BEFORE DELETE ON bank_account
             BEGIN DELETE FROM bank_fund_label_mapping WHERE bank_account_id =\u{a0}OLD.id; END",
        )
        .await
    );
}

/// A trigger whose catalogue row claims another kind: SQLite itself refuses such a file.
#[tokio::test]
async fn dbb_011_a_trigger_disguised_as_a_table_or_an_index_is_refused() {
    for disguise in [
        "CREATE TRIGGER extra AFTER INSERT ON patient BEGIN DELETE FROM fund; END;
         PRAGMA writable_schema = ON;
         UPDATE sqlite_master SET type = 'table' WHERE name = 'extra';",
        "CREATE TRIGGER extra AFTER INSERT ON patient BEGIN DELETE FROM fund; END;
         PRAGMA writable_schema = ON;
         UPDATE sqlite_master SET type = 'index' WHERE name = 'extra';",
    ] {
        assert!(refused_after(disguise).await, "{disguise}");
    }
}

/// A binary built on Windows may have created its triggers with CRLF line ends.
#[tokio::test]
async fn dbb_011_our_trigger_with_other_line_ends_is_accepted() {
    let refused = refused_after(
        "DROP TRIGGER trg_bank_account_delete_labels;
         CREATE TRIGGER trg_bank_account_delete_labels\r\nBEFORE DELETE ON bank_account\r\nBEGIN\r\n    DELETE FROM bank_fund_label_mapping WHERE bank_account_id = OLD.id;\r\nEND",
    )
    .await;
    assert!(!refused);
}
