//! What a restored file must be before it is staged (R9): an intact SQLite database, one of
//! PatientManager's (DBB-010), holding no view, and no trigger
//! but our own (DBB-011). The definitions of its tables are not compared.

use std::collections::HashSet;
use std::path::Path;

use sqlx::sqlite::{SqliteConnectOptions, SqliteConnection};
use sqlx::{ConnectOptions, Connection};

use super::db_backup::DbBackupFailure;
use super::logger::BACKEND;

/// DBB-010 — the tables every version of the application has had.
const TABLES: [&str; 9] = [
    "patient",
    "fund",
    "procedure_type",
    "procedure",
    "fund_payment_group",
    "fund_payment_line",
    "bank_account",
    "bank_transfer",
    "bank_fund_label_mapping",
];

/// Refuses the decompressed file at `path` unless it can become the live database.
///
/// Every reason the user's file is unusable is `Unusable`; the log says which.
pub(super) async fn validate(path: &Path) -> Result<(), DbBackupFailure> {
    let mut backup = SqliteConnectOptions::new()
        .filename(path)
        .read_only(true)
        .disable_statement_logging()
        .connect()
        .await
        .map_err(unreadable)?;

    let checked = check(&mut backup).await;
    if let Err(e) = backup.close().await {
        tracing::warn!(target: BACKEND, error = %e, "Cannot close the checked backup");
    }
    checked
}

async fn check(backup: &mut SqliteConnection) -> Result<(), DbBackupFailure> {
    let integrity: String = sqlx::query_scalar("PRAGMA integrity_check")
        .fetch_one(&mut *backup)
        .await
        .map_err(unreadable)?;
    if integrity != "ok" {
        tracing::error!(target: BACKEND, result = %integrity, "Backup file integrity check failed");
        return Err(DbBackupFailure::Unusable);
    }
    ensure_ours(backup).await?;
    ensure_nothing_foreign_acts(backup).await
}

/// DBB-010 — one of PatientManager's databases: every table, and a migration history the next
/// start can read. A runtime query: it reads the picked file, not the schema a macro checks.
async fn ensure_ours(backup: &mut SqliteConnection) -> Result<(), DbBackupFailure> {
    let found: HashSet<String> =
        sqlx::query_scalar("SELECT name FROM sqlite_master WHERE type = 'table'")
            .fetch_all(&mut *backup)
            .await
            .map_err(unreadable)?
            .into_iter()
            .collect();
    if let Some(table) = TABLES.iter().find(|table| !found.contains(**table)) {
        tracing::error!(target: BACKEND, table, "Backup file lacks a table of the application");
        return Err(DbBackupFailure::Unusable);
    }
    let applied: i64 = sqlx::query_scalar(
        "SELECT COUNT(version) FROM _sqlx_migrations WHERE success AND checksum IS NOT NULL",
    )
    .fetch_one(&mut *backup)
    .await
    .map_err(unreadable)?;
    if applied == 0 {
        tracing::error!(target: BACKEND, "Backup file has an empty migration history");
        return Err(DbBackupFailure::Unusable);
    }
    Ok(())
}

/// DBB-011 — no view, and no trigger but those a version of the application created.
async fn ensure_nothing_foreign_acts(backup: &mut SqliteConnection) -> Result<(), DbBackupFailure> {
    let acting = acting_objects(backup).await.map_err(unreadable)?;
    if acting.is_empty() {
        return Ok(());
    }
    let ours = triggers_of_every_version().await.map_err(|e| {
        tracing::error!(target: BACKEND, error = %e, "Cannot list the application's own triggers");
        DbBackupFailure::Failed
    })?;
    let foreign = acting.difference(&ours).count();
    if foreign > 0 {
        tracing::error!(target: BACKEND, foreign, "Backup file holds views or triggers not ours");
        return Err(DbBackupFailure::Unusable);
    }
    Ok(())
}

/// Everything in the catalogue that is neither a table nor an index, by its text, its line
/// ends and spacing aside: a Windows build once created its triggers with CRLF.
async fn acting_objects(conn: &mut SqliteConnection) -> Result<HashSet<String>, sqlx::Error> {
    let texts: Vec<Option<String>> =
        sqlx::query_scalar("SELECT sql FROM sqlite_master WHERE type NOT IN ('table', 'index')")
            .fetch_all(conn)
            .await?;
    Ok(texts
        .into_iter()
        .map(|sql| {
            let sql = sql.unwrap_or_default();
            sql.split_ascii_whitespace().collect::<Vec<_>>().join(" ")
        })
        .collect())
}

/// The triggers an empty database goes through as the migrations run one by one: those of
/// this version and of every earlier one.
async fn triggers_of_every_version() -> Result<HashSet<String>, sqlx::Error> {
    let mut empty = SqliteConnectOptions::new()
        .in_memory(true)
        .foreign_keys(false)
        .disable_statement_logging()
        .connect()
        .await?;
    let mut triggers = HashSet::new();
    for migration in sqlx::migrate!("./migrations").iter() {
        sqlx::raw_sql(migration.sql.clone())
            .execute(&mut empty)
            .await?;
        triggers.extend(acting_objects(&mut empty).await?);
    }
    empty.close().await?;
    Ok(triggers)
}

fn unreadable(error: sqlx::Error) -> DbBackupFailure {
    tracing::error!(target: BACKEND, %error, "Cannot read the backup file as a database");
    DbBackupFailure::Unusable
}

#[cfg(test)]
#[path = "db_backup_check_tests.rs"]
mod tests;
