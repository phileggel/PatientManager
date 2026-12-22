use std::sync::Arc;

use crate::shared::db_backup::{self, DbBackupFailure};
use crate::shared::Database;

use super::error::DbBackupError;

/// Makes and stages backups of the database (R8–R11): the work is the database layer's, its
/// failures become this use case's errors.
pub struct DbBackupOrchestrator {
    db: Arc<Database>,
}

impl DbBackupOrchestrator {
    pub fn new(db: Arc<Database>) -> Self {
        Self { db }
    }

    /// Exports the active database, compressed, to `dest_path` (R7, R8).
    pub async fn export_database(&self, dest_path: String) -> Result<(), DbBackupError> {
        db_backup::export(&self.db, &dest_path)
            .await
            .map_err(|_| DbBackupError::ExportFailed)
    }

    /// Checks the backup at `source_path` and stages it for the next start (R9, R10).
    pub async fn import_database(&self, source_path: String) -> Result<(), DbBackupError> {
        db_backup::stage_import(&self.db, &source_path)
            .await
            .map_err(|failure| match failure {
                DbBackupFailure::Failed => DbBackupError::ImportFailed,
                DbBackupFailure::Unusable => DbBackupError::BackupCorrupted,
            })
    }
}

#[cfg(test)]
#[path = "orchestrator_tests.rs"]
mod tests;
