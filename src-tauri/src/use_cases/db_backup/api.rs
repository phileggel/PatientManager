use std::sync::Arc;

use chrono::Local;
use tauri::{State, WebviewWindow};

use crate::shared::logger::BACKEND;

use super::automatic::{AutomaticBackupService, AutomaticBackupState};
use super::dialogs::{self, BackupDialogTexts};
use super::error::DbBackupError;
use super::orchestrator::DbBackupOrchestrator;

/// R2 — asks where the export goes, in a dialog of the backend: the path never goes through
/// the WebView (ADR-012). `false` when the user gives up.
#[tauri::command]
pub async fn pick_export_file(
    texts: BackupDialogTexts,
    window: WebviewWindow,
    orchestrator: State<'_, Arc<DbBackupOrchestrator>>,
) -> Result<bool, DbBackupError> {
    tracing::info!(target: BACKEND, "pick_export_file command");
    let name = format!("backup_{}.db.gz", Local::now().format("%Y%m%d_%H%M%S"));
    let start = orchestrator.last_picked_folder().await;
    let Some(picked) = dialogs::pick_destination(&window, &texts, start, &name).await else {
        return Ok(false);
    };
    orchestrator.keep_export_file(&picked).await.map(|()| true)
}

/// Exports the active database, compressed, to the file picked last (R7, R8).
#[tauri::command]
pub async fn export_database(
    orchestrator: State<'_, Arc<DbBackupOrchestrator>>,
) -> Result<(), DbBackupError> {
    tracing::info!(target: BACKEND, "export_database command");
    orchestrator.export_database().await
}

/// R4 — asks which backup to restore, in a dialog of the backend (ADR-012). `false` when the
/// user gives up.
#[tauri::command]
pub async fn pick_restore_file(
    texts: BackupDialogTexts,
    window: WebviewWindow,
    orchestrator: State<'_, Arc<DbBackupOrchestrator>>,
) -> Result<bool, DbBackupError> {
    tracing::info!(target: BACKEND, "pick_restore_file command");
    let start = orchestrator.last_picked_folder().await;
    let Some(picked) = dialogs::pick_backup(&window, &texts, start).await else {
        return Ok(false);
    };
    orchestrator.keep_restore_file(&picked).await.map(|()| true)
}

/// Decompresses, validates, and stages the backup picked last (R9, R10). The replacement takes
/// effect on the next start: the frontend relaunches the application once this succeeds (R6).
#[tauri::command]
pub async fn import_database(
    orchestrator: State<'_, Arc<DbBackupOrchestrator>>,
) -> Result<(), DbBackupError> {
    tracing::info!(target: BACKEND, "import_database command");
    orchestrator.import_database().await
}

/// The automatic backup as it stands, once the attempt under way ends.
#[tauri::command]
pub async fn get_automatic_backup(
    automatic: State<'_, Arc<AutomaticBackupService>>,
) -> Result<AutomaticBackupState, DbBackupError> {
    Ok(automatic.state().await)
}

/// DBB-024 — asks for the folder of the automatic backup and makes one there. None when the
/// user gives up: nothing changes.
#[tauri::command]
pub async fn choose_automatic_backup_folder(
    title: String,
    window: WebviewWindow,
    automatic: State<'_, Arc<AutomaticBackupService>>,
) -> Result<Option<AutomaticBackupState>, DbBackupError> {
    tracing::info!(target: BACKEND, "choose_automatic_backup_folder command");
    let start = automatic.last_picked_folder().await;
    let Some(folder) = dialogs::pick_folder(&window, &title, start).await else {
        return Ok(None);
    };
    let now = Local::now().naive_local();
    automatic.choose_folder(folder, now).await.map(Some)
}

/// DBB-029, DBB-031 — turns the automatic backup on or off.
#[tauri::command]
pub async fn set_automatic_backup(
    is_on: bool,
    automatic: State<'_, Arc<AutomaticBackupService>>,
) -> Result<AutomaticBackupState, DbBackupError> {
    tracing::info!(target: BACKEND, is_on, "set_automatic_backup command");
    automatic.set_on(is_on, Local::now().naive_local()).await
}

/// DBB-027 — tries a failed automatic backup again.
#[tauri::command]
pub async fn retry_automatic_backup(
    automatic: State<'_, Arc<AutomaticBackupService>>,
) -> Result<AutomaticBackupState, DbBackupError> {
    tracing::info!(target: BACKEND, "retry_automatic_backup command");
    Ok(automatic.retry(Local::now().naive_local()).await)
}
