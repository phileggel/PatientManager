use std::path::{Path, PathBuf};
use std::sync::Arc;

use tokio::sync::Mutex;

use crate::shared::db_backup::{self, DbBackupFailure};
use crate::shared::logger::BACKEND;
use crate::shared::secure_path::{self, PathPolicy};
use crate::shared::Database;

use super::automatic::AutomaticBackupService;
use super::error::DbBackupError;

/// What a backup's file is called.
const BACKUP_FILE: &[&str] = &["gz"];

/// Makes and stages backups of the database (R8–R11): the work is the database layer's, its
/// failures become this use case's errors. The files the user picked are held here: the
/// screen never sees their paths (ADR-012).
pub struct DbBackupOrchestrator {
    db: Arc<Database>,
    automatic: Arc<AutomaticBackupService>,
    export_file: Mutex<Option<PathBuf>>,
    restore_file: Mutex<Option<PathBuf>>,
}

impl DbBackupOrchestrator {
    /// `automatic` remembers the folder of the last dialog, for every dialog of the window.
    pub fn new(db: Arc<Database>, automatic: Arc<AutomaticBackupService>) -> Self {
        Self {
            db,
            automatic,
            export_file: Mutex::default(),
            restore_file: Mutex::default(),
        }
    }

    /// Where the next dialog opens.
    pub async fn last_picked_folder(&self) -> Option<PathBuf> {
        self.automatic.last_picked_folder().await
    }

    /// Holds the file a dialog gave for the next export (DBB-015).
    pub async fn keep_export_file(&self, picked: &Path) -> Result<(), DbBackupError> {
        let policy = PathPolicy::NewFileInExistingDir {
            extensions: BACKUP_FILE,
        };
        self.keep(&self.export_file, picked, policy).await
    }

    /// Holds the backup a dialog gave for the next restore (DBB-015).
    pub async fn keep_restore_file(&self, picked: &Path) -> Result<(), DbBackupError> {
        let policy = PathPolicy::ExistingFile {
            extensions: BACKUP_FILE,
        };
        self.keep(&self.restore_file, picked, policy).await
    }

    /// The file picked before goes first: a pick that is refused leaves none.
    async fn keep(
        &self,
        slot: &Mutex<Option<PathBuf>>,
        picked: &Path,
        policy: PathPolicy,
    ) -> Result<(), DbBackupError> {
        let mut kept = slot.lock().await;
        *kept = None;
        *kept = Some(secure_path::validate_picked_path(picked, policy)?);
        self.automatic.remember_picked(picked).await;
        Ok(())
    }

    /// Exports the active database, compressed, to the file picked last (R7, R8).
    pub async fn export_database(&self) -> Result<(), DbBackupError> {
        let Some(dest) = self.export_file.lock().await.take() else {
            tracing::error!(target: BACKEND, "export_database: no file was picked");
            return Err(DbBackupError::ExportFailed);
        };
        db_backup::export(&self.db, &dest)
            .await
            .map_err(|_| DbBackupError::ExportFailed)?;
        self.automatic.forget_file(&dest).await;
        Ok(())
    }

    /// Checks the backup picked last and stages it for the next start (R9, R10).
    pub async fn import_database(&self) -> Result<(), DbBackupError> {
        let Some(source) = self.restore_file.lock().await.take() else {
            tracing::error!(target: BACKEND, "import_database: no file was picked");
            return Err(DbBackupError::ImportFailed);
        };
        db_backup::stage_import(&self.db, &source)
            .await
            .map_err(|failure| match failure {
                DbBackupFailure::Failed => DbBackupError::ImportFailed,
                DbBackupFailure::Unusable => DbBackupError::BackupCorrupted,
            })
    }
}
