use super::*;
use flate2::{write::GzEncoder, Compression};
use std::io::Write;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

async fn orchestrator() -> (TempDir, DbBackupOrchestrator) {
    let dir = tempfile::tempdir().unwrap();
    let db = Database::new(dir.path().to_path_buf(), false)
        .await
        .unwrap();
    (dir, DbBackupOrchestrator::new(Arc::new(db)))
}

fn file(dir: &Path, bytes: &[u8]) -> String {
    let path: PathBuf = dir.join("picked.db.gz");
    std::fs::write(&path, bytes).unwrap();
    path.to_str().unwrap().to_string()
}

#[tokio::test]
async fn an_export_that_fails_is_export_failed() {
    let (dir, orchestrator) = orchestrator().await;
    let unreachable = dir.path().join("missing").join("backup.db.gz");
    let result = orchestrator
        .export_database(unreachable.to_str().unwrap().to_string())
        .await;
    assert!(
        matches!(result, Err(DbBackupError::ExportFailed)),
        "{result:?}"
    );
}

#[tokio::test]
async fn a_file_that_cannot_be_decompressed_is_import_failed() {
    let (dir, orchestrator) = orchestrator().await;
    let picked = file(dir.path(), b"not gzip");
    let result = orchestrator.import_database(picked).await;
    assert!(
        matches!(result, Err(DbBackupError::ImportFailed)),
        "{result:?}"
    );
}

#[tokio::test]
async fn a_file_that_is_no_database_is_backup_corrupted() {
    let (dir, orchestrator) = orchestrator().await;
    let mut gzip = GzEncoder::new(Vec::new(), Compression::default());
    gzip.write_all(b"not a database").unwrap();
    let picked = file(dir.path(), &gzip.finish().unwrap());
    let result = orchestrator.import_database(picked).await;
    assert!(
        matches!(result, Err(DbBackupError::BackupCorrupted)),
        "{result:?}"
    );
}
