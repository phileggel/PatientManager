//! A backup made and staged on a real database: what the user is told when it fails
//! (R8, R9), and that a backup goes back in.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use flate2::{write::GzEncoder, Compression};
use patient_manager_app::{
    shared::{event_bus::EventBus, Database},
    use_cases::db_backup::{AutomaticBackupService, DbBackupError, DbBackupOrchestrator},
};
use tempfile::TempDir;

async fn orchestrator() -> (TempDir, DbBackupOrchestrator) {
    let dir = tempfile::tempdir().unwrap();
    let db = Database::new(dir.path().to_path_buf(), false)
        .await
        .unwrap();
    let db = Arc::new(db);
    let automatic = AutomaticBackupService::new(db.clone(), Arc::new(EventBus::new()));
    (dir, DbBackupOrchestrator::new(db, Arc::new(automatic)))
}

fn file(dir: &Path, bytes: &[u8]) -> PathBuf {
    let path = dir.join("picked.db.gz");
    std::fs::write(&path, bytes).unwrap();
    path
}

#[tokio::test]
async fn an_exported_backup_is_staged_for_the_next_start() {
    let (dir, orchestrator) = orchestrator().await;
    let backup = dir.path().join("backup.db.gz");
    orchestrator.keep_export_file(&backup).await.unwrap();
    orchestrator.export_database().await.unwrap();
    orchestrator.keep_restore_file(&backup).await.unwrap();
    orchestrator.import_database().await.unwrap();
    assert!(dir.path().join("patient_manager.db.pending").exists());
}

#[tokio::test]
async fn an_export_that_fails_is_export_failed() {
    let (dir, orchestrator) = orchestrator().await;
    let unplugged = dir.path().join("unplugged");
    std::fs::create_dir(&unplugged).unwrap();
    let picked = unplugged.join("backup.db.gz");
    orchestrator.keep_export_file(&picked).await.unwrap();
    std::fs::remove_dir(&unplugged).unwrap();
    let result = orchestrator.export_database().await;
    assert!(
        matches!(result, Err(DbBackupError::ExportFailed)),
        "{result:?}"
    );
}

#[tokio::test]
async fn r9_a_file_that_cannot_be_decompressed_is_import_failed() {
    let (dir, orchestrator) = orchestrator().await;
    let picked = file(dir.path(), b"not gzip");
    orchestrator.keep_restore_file(&picked).await.unwrap();
    let result = orchestrator.import_database().await;
    assert!(
        matches!(result, Err(DbBackupError::ImportFailed)),
        "{result:?}"
    );
}

#[tokio::test]
async fn r9_a_file_that_is_no_database_is_backup_corrupted() {
    let (dir, orchestrator) = orchestrator().await;
    let mut gzip = GzEncoder::new(Vec::new(), Compression::default());
    gzip.write_all(b"not a database").unwrap();
    let picked = file(dir.path(), &gzip.finish().unwrap());
    orchestrator.keep_restore_file(&picked).await.unwrap();
    let result = orchestrator.import_database().await;
    assert!(
        matches!(result, Err(DbBackupError::BackupCorrupted)),
        "{result:?}"
    );
}

/// DBB-015 — a file that is no backup is refused when it is picked.
#[tokio::test]
async fn dbb_015_a_file_of_another_kind_is_path_rejected() {
    let (dir, orchestrator) = orchestrator().await;
    let picked = dir.path().join("backup.txt");
    std::fs::write(&picked, b"text").unwrap();
    for result in [
        orchestrator.keep_export_file(&picked).await,
        orchestrator.keep_restore_file(&picked).await,
    ] {
        assert!(
            matches!(result, Err(DbBackupError::PathRejected)),
            "{result:?}"
        );
    }
}

/// A pick that is refused leaves nothing to restore, the file picked before included.
#[tokio::test]
async fn dbb_015_a_refused_pick_forgets_the_one_before() {
    let (dir, orchestrator) = orchestrator().await;
    let backup = dir.path().join("backup.db.gz");
    orchestrator.keep_export_file(&backup).await.unwrap();
    orchestrator.export_database().await.unwrap();
    orchestrator.keep_restore_file(&backup).await.unwrap();

    let refused = orchestrator.keep_restore_file(dir.path()).await;

    assert!(matches!(refused, Err(DbBackupError::PathRejected)));
    let restored = orchestrator.import_database().await;
    assert!(matches!(restored, Err(DbBackupError::ImportFailed)));
}

/// One file picked is used once: without another, there is nothing to export or to restore.
#[tokio::test]
async fn a_file_picked_is_used_once() {
    let (dir, orchestrator) = orchestrator().await;
    let backup = dir.path().join("backup.db.gz");
    orchestrator.keep_export_file(&backup).await.unwrap();
    orchestrator.export_database().await.unwrap();
    assert!(matches!(
        orchestrator.export_database().await,
        Err(DbBackupError::ExportFailed)
    ));
    assert!(matches!(
        orchestrator.import_database().await,
        Err(DbBackupError::ImportFailed)
    ));
}
