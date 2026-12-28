//! The database as one file: exported compressed, and staged to replace the live one at the
//! next start, where `db` puts it in place (R8–R11).

use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::db::{pending_path_for, temp_export_path, temp_import_path, Database};
use super::db_backup_check;
use super::export_leftover::ExportNote;
use super::logger::{why_it_stopped, BACKEND};
use super::secure_path;

/// DBB-025 — why a backup could not be made. The cause is logged where it happens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum ExportFailure {
    FolderMissing,
    NotWritable,
    DiskFull,
    /// The copy could not be made.
    Failed,
}

impl ExportFailure {
    /// What an error while writing in the folder of `dest` comes from.
    fn of_writing(error: &io::Error, dest: &Path) -> Self {
        match error.kind() {
            io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => {
                Self::NotWritable
            }
            io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => Self::DiskFull,
            // A disk unplugged answers an error of its own on some systems.
            _ if !dest.parent().is_some_and(Path::is_dir) => Self::FolderMissing,
            _ => Self::Failed,
        }
    }

    /// What an error of SQLite's own copy comes from.
    fn of_copy(error: &sqlx::Error) -> Self {
        let code = error.as_database_error().and_then(|e| e.code());
        match code.as_deref() {
            Some(SQLITE_FULL) => Self::DiskFull,
            _ => Self::Failed,
        }
    }
}

/// SQLite's code for a disk with no room left.
const SQLITE_FULL: &str = "13";

/// Why a backup could not be staged. The cause is logged where it happens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub(crate) enum DbBackupFailure {
    /// Reading, decompressing or writing failed.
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
pub(crate) async fn export(
    db: &Database,
    dest_path: impl AsRef<Path>,
) -> Result<(), ExportFailure> {
    tracing::info!(target: BACKEND, "Starting database export");

    let db_dir = db_dir(db).ok_or(ExportFailure::Failed)?;

    let temp_path = temp_export_path(&db_dir);

    // Ensure temp file is cleaned up even on failure
    let result = do_export(db, &db_dir, &temp_path, dest_path.as_ref()).await;

    if temp_path.exists() {
        if let Err(e) = fs::remove_file(&temp_path) {
            tracing::warn!(target: BACKEND, error = %e, "Failed to remove temp export file");
        }
    }

    result?;
    tracing::info!(target: BACKEND, "Database export completed");
    Ok(())
}

async fn do_export(
    db: &Database,
    db_dir: &Path,
    temp_path: &Path,
    dest_path: &Path,
) -> Result<(), ExportFailure> {
    // Create a clean, consistent copy via VACUUM INTO (R8)
    let temp_str = temp_path.to_str().ok_or_else(|| {
        tracing::error!(target: BACKEND, "Temp export path contains invalid UTF-8");
        ExportFailure::Failed
    })?;

    sqlx::query("VACUUM INTO ?")
        .bind(temp_str)
        .execute(db.get_pool())
        .await
        .map_err(|e| {
            tracing::error!(target: BACKEND, error = %e, "VACUUM INTO failed");
            ExportFailure::of_copy(&e)
        })?;

    // Compress temp file → destination (R7)
    let input = fs::File::open(temp_path).map_err(|e| {
        tracing::error!(target: BACKEND, error = %e, "Cannot open temp export file");
        ExportFailure::Failed
    })?;
    // An existing file is replaced, a link at the name never followed (#512);
    // the copy and the fsync block, so they run off the async runtime.
    let (dest, db_dir) = (dest_path.to_path_buf(), db_dir.to_path_buf());
    tokio::task::spawn_blocking(move || {
        let temp = secure_path::temp_beside(&dest)?;
        // DBB-012 — should the application stop before the end, the next start knows the file.
        let note = ExportNote::write(&db_dir, &temp)?;
        let written = secure_path::write_through(&temp, &dest, |output| {
            let mut encoder = GzEncoder::new(output, Compression::default());
            io::copy(&mut io::BufReader::new(input), &mut encoder)?;
            encoder.finish().map(drop)
        });
        note.settle();
        written
    })
    .await
    .unwrap_or_else(|joined| Err(io::Error::other(why_it_stopped(&joined))))
    .map_err(|e| {
        tracing::error!(target: BACKEND, error = %e, "Cannot write the compressed export");
        ExportFailure::of_writing(&e, dest_path)
    })?;

    Ok(())
}

/// Decompresses and validates the backup at `source_path`, then stages it
/// as a pending import (R9, R10). The active database is not modified — the
/// replacement takes effect on next startup (R11 startup check in `Database::new`).
pub(crate) async fn stage_import(
    db: &Database,
    source_path: impl AsRef<Path>,
) -> Result<(), DbBackupFailure> {
    tracing::info!(target: BACKEND, "Starting database import");

    let db_dir = db_dir(db).ok_or(DbBackupFailure::Failed)?;

    let temp_path = temp_import_path(&db_dir);
    let pending_path = pending_path_for(db.get_path());

    // Ensure temp file is cleaned up on failure
    let result = do_import(source_path.as_ref(), &temp_path, &pending_path).await;

    if result.is_err() && temp_path.exists() {
        if let Err(e) = fs::remove_file(&temp_path) {
            tracing::warn!(target: BACKEND, error = %e, "Failed to remove temp import file");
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
    source_path: &Path,
    temp_path: &Path,
    pending_path: &Path,
) -> Result<(), DbBackupFailure> {
    // Decompress source → temp (R9): up to 2 GB, so off the async runtime.
    let (source, temp) = (source_path.to_path_buf(), temp_path.to_path_buf());
    tokio::task::spawn_blocking(move || decompress(&source, &temp))
        .await
        .unwrap_or_else(|joined| {
            tracing::error!(target: BACKEND, reason = why_it_stopped(&joined), "The decompression did not end");
            Err(DbBackupFailure::Failed)
        })?;

    // Validate the decompressed database (R9) — a bad payload is a corrupt
    // backup, distinct from an I/O failure.
    db_backup_check::validate(temp_path).await?;

    // Stage as pending — active database is not touched (R10)
    fs::rename(temp_path, pending_path).map_err(|e| {
        tracing::error!(target: BACKEND, error = %e, "Failed to stage pending database import");
        DbBackupFailure::Failed
    })?;

    Ok(())
}

fn decompress(source: &Path, temp: &Path) -> Result<(), DbBackupFailure> {
    let input = fs::File::open(source).map_err(|e| {
        tracing::error!(target: BACKEND, error = %e, "Cannot open backup file");
        DbBackupFailure::Failed
    })?;
    let output = fs::File::create(temp).map_err(|e| {
        tracing::error!(target: BACKEND, error = %e, "Cannot create temp import file");
        DbBackupFailure::Failed
    })?;
    let mut decoder = GzDecoder::new(io::BufReader::new(input));
    let mut writer = io::BufWriter::new(output);
    copy_capped(&mut decoder, &mut writer, MAX_DECOMPRESSED_BYTES)?;
    io::Write::flush(&mut writer).map_err(|e| {
        tracing::error!(target: BACKEND, error = %e, "Cannot write temp import file");
        DbBackupFailure::Failed
    })
}

/// The directory holding the active database file.
fn db_dir(db: &Database) -> Option<PathBuf> {
    let folder = db.get_path().parent().map(Path::to_path_buf);
    if folder.is_none() {
        tracing::error!(target: BACKEND, "Cannot determine database directory");
    }
    folder
}

#[cfg(test)]
#[path = "db_backup_tests.rs"]
mod tests;
