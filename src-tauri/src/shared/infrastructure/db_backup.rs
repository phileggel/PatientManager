//! The database as one file: exported compressed, and staged to replace the live one at the
//! next start, where `db` puts it in place (R8–R11).

use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::db::{pending_path_for, Database};
use super::logger::BACKEND;
use super::secure_path;

/// Why a backup could not be made or staged. The cause is logged where it happens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DbBackupFailure {
    /// Reading, writing, compressing or decompressing failed.
    #[error("the backup operation failed")]
    Failed,
    /// The file to restore is no usable backup.
    #[error("the file is not a usable backup")]
    Unusable,
}

/// The most a backup may decompress to: far above any practice's database, it
/// stops a crafted archive from filling the disk (DEBT-065).
const MAX_DECOMPRESSED_BYTES: u64 = 2 * 1024 * 1024 * 1024;

/// Copy a decompressing reader into `writer`, refusing a payload above `cap`
/// as a corrupt backup.
fn copy_capped(
    reader: &mut impl io::Read,
    writer: &mut impl io::Write,
    cap: u64,
) -> Result<(), DbBackupFailure> {
    let copied = io::copy(&mut io::Read::take(&mut *reader, cap + 1), writer).map_err(|e| {
        tracing::error!(target: BACKEND, error = %e, "Gzip decompression failed");
        DbBackupFailure::Failed
    })?;
    if copied > cap {
        tracing::error!(target: BACKEND, cap, "Backup decompresses past its size cap");
        return Err(DbBackupFailure::Unusable);
    }
    Ok(())
}

/// Exports the active database to a gzip-compressed file at `dest_path` (R7, R8).
///
/// Uses `VACUUM INTO` to produce a clean, consistent snapshot without
/// interrupting active connections, then compresses the result with gzip.
/// Temporary files are always cleaned up (R11).
pub async fn export(db: &Database, dest_path: &str) -> Result<(), DbBackupFailure> {
    tracing::info!(target: BACKEND, "Starting database export");

    let db_dir = db_dir(db)?;

    let temp_path = db_dir.join("patient_manager.db.tmp_export");

    // Ensure temp file is cleaned up even on failure
    let result = do_export(db, &temp_path, dest_path).await;

    if temp_path.exists() {
        if let Err(e) = fs::remove_file(&temp_path) {
            tracing::warn!(target: BACKEND, "Failed to remove temp export file: {e}");
        }
    }

    result?;
    tracing::info!(target: BACKEND, "Database export completed");
    Ok(())
}

async fn do_export(
    db: &Database,
    temp_path: &Path,
    dest_path: &str,
) -> Result<(), DbBackupFailure> {
    // Create a clean, consistent copy via VACUUM INTO (R8)
    let temp_str = temp_path.to_str().ok_or_else(|| {
        tracing::error!(target: BACKEND, "Temp export path contains invalid UTF-8");
        DbBackupFailure::Failed
    })?;

    sqlx::query("VACUUM INTO ?")
        .bind(temp_str)
        .execute(db.get_pool())
        .await
        .map_err(|e| {
            tracing::error!(target: BACKEND, error = %e, "VACUUM INTO failed");
            DbBackupFailure::Failed
        })?;

    // Compress temp file → destination (R7)
    let input = fs::File::open(temp_path).map_err(|e| {
        tracing::error!(target: BACKEND, error = %e, "Cannot open temp export file");
        DbBackupFailure::Failed
    })?;
    // An existing file is replaced, a link at the name never followed (#512);
    // the copy and the fsync block, so they run off the async runtime.
    let dest = PathBuf::from(dest_path);
    tokio::task::spawn_blocking(move || {
        secure_path::write_replacing(&dest, |output| {
            let mut encoder = GzEncoder::new(output, Compression::default());
            io::copy(&mut io::BufReader::new(input), &mut encoder)?;
            encoder.finish().map(drop)
        })
    })
    .await
    .unwrap_or_else(|joined| Err(io::Error::other(joined)))
    .map_err(|e| {
        tracing::error!(target: BACKEND, error = %e, "Cannot write the compressed export");
        DbBackupFailure::Failed
    })?;

    Ok(())
}

/// Decompresses and validates the backup at `source_path`, then stages it
/// as a pending import (R9, R10). The active database is not modified — the
/// replacement takes effect on next startup (R11 startup check in `Database::new`).
pub async fn stage_import(db: &Database, source_path: &str) -> Result<(), DbBackupFailure> {
    tracing::info!(target: BACKEND, "Starting database import");

    let db_dir = db_dir(db)?;

    let temp_path = db_dir.join("patient_manager.db.tmp_import");
    let pending_path = pending_path_for(db.get_path());

    // Ensure temp file is cleaned up on failure
    let result = do_import(source_path, &temp_path, &pending_path).await;

    if result.is_err() && temp_path.exists() {
        if let Err(e) = fs::remove_file(&temp_path) {
            tracing::warn!(target: BACKEND, "Failed to remove temp import file: {e}");
        }
    }

    result?;
    tracing::info!(
        target: BACKEND,
        "Database import staged — will take effect on next startup"
    );
    Ok(())
}

async fn do_import(
    source_path: &str,
    temp_path: &Path,
    pending_path: &Path,
) -> Result<(), DbBackupFailure> {
    // Decompress source → temp (R9)
    let input = fs::File::open(source_path).map_err(|e| {
        tracing::error!(target: BACKEND, error = %e, "Cannot open backup file");
        DbBackupFailure::Failed
    })?;
    let output = fs::File::create(temp_path).map_err(|e| {
        tracing::error!(target: BACKEND, error = %e, "Cannot create temp import file");
        DbBackupFailure::Failed
    })?;
    let mut decoder = GzDecoder::new(io::BufReader::new(input));
    let mut writer = io::BufWriter::new(output);
    copy_capped(&mut decoder, &mut writer, MAX_DECOMPRESSED_BYTES)?;
    drop(writer);

    // Validate the decompressed database (R9) — a bad payload is a corrupt
    // backup, distinct from an I/O failure.
    validate_sqlite(temp_path).await?;

    // Stage as pending — active database is not touched (R10)
    fs::rename(temp_path, pending_path).map_err(|e| {
        tracing::error!(target: BACKEND, error = %e, "Failed to stage pending database import");
        DbBackupFailure::Failed
    })?;

    Ok(())
}

/// Opens the SQLite file at `path` and runs `PRAGMA integrity_check`.
///
/// A structurally invalid payload (cannot open as SQLite, or fails the
/// integrity check) means the file is not a usable backup → `Unusable`.
/// A non-UTF-8 path is an internal anomaly on our own generated temp path,
/// not a property of the user's file → `Failed`.
async fn validate_sqlite(path: &Path) -> Result<(), DbBackupFailure> {
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
    use sqlx::ConnectOptions;

    let path_str = path.to_str().ok_or_else(|| {
        tracing::error!(target: BACKEND, "Temp import path contains invalid UTF-8");
        DbBackupFailure::Failed
    })?;

    let opts = SqliteConnectOptions::new()
        .filename(path_str)
        .read_only(true)
        .disable_statement_logging();

    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(opts)
        .await
        .map_err(|e| {
            tracing::error!(target: BACKEND, error = %e, "Cannot open backup file as SQLite database");
            DbBackupFailure::Unusable
        })?;

    let row: (String,) = sqlx::query_as("PRAGMA integrity_check")
        .fetch_one(&pool)
        .await
        .map_err(|e| {
            tracing::error!(target: BACKEND, error = %e, "integrity_check query failed");
            DbBackupFailure::Unusable
        })?;

    pool.close().await;

    if row.0 != "ok" {
        tracing::error!(target: BACKEND, result = %row.0, "Backup file integrity check failed");
        return Err(DbBackupFailure::Unusable);
    }

    Ok(())
}

/// The directory holding the active database file.
fn db_dir(db: &Database) -> Result<PathBuf, DbBackupFailure> {
    db.get_path()
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| {
            tracing::error!(target: BACKEND, "Cannot determine database directory");
            DbBackupFailure::Failed
        })
}

#[cfg(test)]
#[path = "db_backup_tests.rs"]
mod tests;
