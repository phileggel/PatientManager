use serde::Serialize;
use specta::Type;
use thiserror::Error;

use crate::shared::logger::BACKEND;
use crate::shared::secure_path::PathValidationError;

/// Typed error for the database-backup use case.
///
/// `db_backup` orchestrates no bounded context — it is pure infrastructure
/// (filesystem + SQLite snapshotting) — so this is a single flat enum rather
/// than a `{UseCase}Error` composite. Tagged with `code` so each variant emits
/// `{ "code": "..." }` on the wire.
///
/// Variants carry no payload: the underlying `std::io` / `sqlx` detail is logged
/// at the failure site via `tracing::error!` and never crosses the wire (it can
/// leak absolute paths). The frontend maps each code to a localized message.
#[derive(Debug, Clone, Error, Serialize, Type)]
#[serde(tag = "code")]
pub enum DbBackupError {
    /// DBB-015 — the place picked is inside the application's own folders.
    #[error("The selected place belongs to the application")]
    InsideAppFolder,

    /// The path picked was rejected by the secure-path validator (wrong
    /// extension, or wrong file kind).
    #[error("The selected path was rejected")]
    PathRejected,

    /// Producing the compressed snapshot failed (VACUUM, gzip, or file I/O).
    #[error("Failed to export the database")]
    ExportFailed,

    /// Staging the backup failed (decompression, file I/O, or rename).
    #[error("Failed to import the database")]
    ImportFailed,

    /// The selected file is not a usable backup: not an intact SQLite database,
    /// not one of the application's (DBB-010), or holding a view or a trigger
    /// that is not its own (DBB-011).
    #[error("The backup file is corrupt or not a valid database")]
    BackupCorrupted,

    /// What the user chose for the automatic backup could not be written.
    #[error("Failed to save the automatic backup's settings")]
    SettingNotSaved,
}

impl From<PathValidationError> for DbBackupError {
    fn from(refusal: PathValidationError) -> Self {
        tracing::warn!(target: BACKEND, error = %refusal, "Picked path rejected by validator");
        match refusal {
            PathValidationError::InsideAppData => Self::InsideAppFolder,
            _ => Self::PathRejected,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, to_value};

    #[test]
    fn each_variant_emits_a_code() {
        for (err, code) in [
            (DbBackupError::InsideAppFolder, "InsideAppFolder"),
            (DbBackupError::PathRejected, "PathRejected"),
            (DbBackupError::ExportFailed, "ExportFailed"),
            (DbBackupError::ImportFailed, "ImportFailed"),
            (DbBackupError::BackupCorrupted, "BackupCorrupted"),
            (DbBackupError::SettingNotSaved, "SettingNotSaved"),
        ] {
            assert_eq!(to_value(&err).unwrap(), json!({ "code": code }));
        }
    }

    #[test]
    fn dbb_015_a_place_of_the_application_has_its_own_error() {
        let inside = DbBackupError::from(PathValidationError::InsideAppData);
        assert!(matches!(inside, DbBackupError::InsideAppFolder));
        let other = DbBackupError::from(PathValidationError::OutsideAllowedRoot);
        assert!(matches!(other, DbBackupError::PathRejected));
    }
}
