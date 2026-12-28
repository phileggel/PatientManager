use super::*;
use tempfile::tempdir;

/// A file of `folder` whose name holds `part`, if any.
fn file_named(folder: &Path, part: &str) -> Option<String> {
    fs::read_dir(folder)
        .expect("the folder")
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .find(|name| name.contains(part))
}

/// Helper: create a minimal valid SQLite database file at the given path.
async fn create_test_db(path: &PathBuf) {
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
    use sqlx::ConnectOptions;

    let opts = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(true)
        .disable_statement_logging();

    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(opts)
        .await
        .expect("Failed to create test db");

    sqlx::query("CREATE TABLE IF NOT EXISTS test_table (id INTEGER PRIMARY KEY)")
        .execute(&pool)
        .await
        .expect("Failed to create test table");

    pool.close().await;
}

#[tokio::test]
async fn test_export_produces_valid_gzip_sqlite() {
    let dir = tempdir().expect("tempdir");
    let db_path = dir.path().join("patient_manager.db");
    create_test_db(&db_path).await;

    let db = Database::new(dir.path().to_path_buf(), false)
        .await
        .expect("Database::new");

    let dest = dir.path().join("backup.db.gz");
    export(&db, dest.to_str().unwrap())
        .await
        .expect("export_database");

    assert!(dest.exists(), "backup file should exist");
    let left = file_named(dir.path(), "tmp_export");
    assert_eq!(left, None, "the temporary copy is removed");
    let size = dest.metadata().expect("the backup's metadata").len();
    assert!(size > 0, "backup file should not be empty");

    // Verify it is a valid gzip stream
    let file = fs::File::open(&dest).unwrap();
    let mut decoder = GzDecoder::new(io::BufReader::new(file));
    let mut buf = Vec::new();
    io::Read::read_to_end(&mut decoder, &mut buf).expect("should decompress without error");
    // SQLite magic header: "SQLite format 3\0"
    assert!(
        buf.starts_with(b"SQLite format 3"),
        "decompressed content should be SQLite"
    );
}

#[test]
fn debt_065_a_payload_past_the_cap_is_a_corrupt_backup() {
    let mut out = Vec::new();
    let err = copy_capped(&mut io::Cursor::new(vec![0u8; 11]), &mut out, 10).unwrap_err();
    assert!(matches!(err, DbBackupFailure::Unusable), "{err:?}");
}

#[test]
fn debt_065_a_payload_within_the_cap_is_copied_whole() {
    let mut out = Vec::new();
    copy_capped(&mut io::Cursor::new(vec![7u8; 10]), &mut out, 10).expect("within the cap");
    assert_eq!(out, vec![7u8; 10]);
}

#[tokio::test]
async fn test_import_stages_pending_file() {
    let dir = tempdir().expect("tempdir");
    let db_path = dir.path().join("patient_manager.db");
    create_test_db(&db_path).await;

    let db = Database::new(dir.path().to_path_buf(), false)
        .await
        .expect("Database::new");

    // Export first
    let backup = dir.path().join("backup.db.gz");
    export(&db, backup.to_str().unwrap())
        .await
        .expect("export_database");

    // Import the backup
    stage_import(&db, backup.to_str().unwrap())
        .await
        .expect("import_database");

    // Pending file should exist; active db should still be there
    let pending = dir.path().join("patient_manager.db.pending");
    assert!(pending.exists(), "pending file should be staged");
    assert!(db_path.exists(), "active database should still exist");
}

#[tokio::test]
async fn test_import_rejects_invalid_gzip() {
    let dir = tempdir().expect("tempdir");
    let db_path = dir.path().join("patient_manager.db");
    create_test_db(&db_path).await;

    let db = Database::new(dir.path().to_path_buf(), false)
        .await
        .expect("Database::new");

    // Write garbage as a "backup"
    let bad_backup = dir.path().join("bad.db.gz");
    fs::write(&bad_backup, b"this is not gzip").unwrap();

    let result = stage_import(&db, bad_backup.to_str().unwrap()).await;

    assert!(
        matches!(result, Err(DbBackupFailure::Failed)),
        "invalid gzip should be Failed, got {result:?}"
    );
    // Pending file must NOT have been staged
    assert!(
        !dir.path().join("patient_manager.db.pending").exists(),
        "no pending file on failure"
    );
}

/// R9: valid gzip wrapping a non-SQLite payload → integrity_check fails →
/// `Unusable`, no pending file staged.
#[tokio::test]
async fn test_import_rejects_valid_gzip_with_non_sqlite_content() {
    use std::io::Write;

    let dir = tempdir().expect("tempdir");
    create_test_db(&dir.path().join("patient_manager.db")).await;

    let db = Database::new(dir.path().to_path_buf(), false)
        .await
        .expect("Database::new");

    // Build a valid gzip wrapping plain text (not a SQLite file)
    let bad_backup = dir.path().join("bad_content.db.gz");
    let file = fs::File::create(&bad_backup).unwrap();
    let mut encoder = GzEncoder::new(file, Compression::default());
    encoder.write_all(b"this is not a sqlite database").unwrap();
    encoder.finish().unwrap();

    let result = stage_import(&db, bad_backup.to_str().unwrap()).await;

    assert!(
        matches!(result, Err(DbBackupFailure::Unusable)),
        "non-SQLite gzip content should be Unusable, got {result:?}"
    );
    assert!(
        !dir.path().join("patient_manager.db.pending").exists(),
        "no pending file on failure"
    );
}

/// DBB-025 — each cause of a failed write has its own reason.
#[test]
fn dbb_025_what_a_failed_write_comes_from() {
    let dir = tempdir().expect("tempdir");
    let dest = dir.path().join("backup.db.gz");
    for (kind, reason) in [
        (io::ErrorKind::StorageFull, ExportFailure::DiskFull),
        (io::ErrorKind::QuotaExceeded, ExportFailure::DiskFull),
        (io::ErrorKind::PermissionDenied, ExportFailure::NotWritable),
        (
            io::ErrorKind::ReadOnlyFilesystem,
            ExportFailure::NotWritable,
        ),
        (io::ErrorKind::InvalidData, ExportFailure::Failed),
    ] {
        assert_eq!(
            ExportFailure::of_writing(&kind.into(), &dest),
            reason,
            "{kind:?}"
        );
    }
}

/// R11: export failure leaves no temp file behind.
/// The destination is in a folder that does not exist, so the write fails.
#[tokio::test]
async fn test_export_cleans_up_temp_file_on_failure() {
    let dir = tempdir().expect("tempdir");
    create_test_db(&dir.path().join("patient_manager.db")).await;

    let db = Database::new(dir.path().to_path_buf(), false)
        .await
        .expect("Database::new");

    let bad_dest = dir.path().join("nonexistent_dir").join("backup.db.gz");
    let result = export(&db, bad_dest.to_str().unwrap()).await;

    assert!(
        matches!(result, Err(ExportFailure::FolderMissing)),
        "unreachable destination should be FolderMissing, got {result:?}"
    );
    let left = file_named(dir.path(), "tmp_export");
    assert_eq!(left, None, "temp export file should be removed on failure");
    // DBB-013 — the folder is missing: the note stays, for the next start.
    assert!(file_named(dir.path(), ".export_note").is_some());
}

/// #980 — a copy an earlier export left does not stop the next one.
#[tokio::test]
async fn r11_an_export_succeeds_beside_the_copy_of_an_unfinished_one() {
    let dir = tempdir().expect("tempdir");
    let db = Database::new(dir.path().to_path_buf(), false)
        .await
        .expect("Database::new");
    let left = dir.path().join("patient_manager.db.tmp_export");
    fs::write(&left, b"an unfinished export").unwrap();
    let dest = dir.path().join("backup.db.gz");

    export(&db, dest.to_str().unwrap()).await.expect("export");

    assert!(dest.exists());
    // DBB-012 — nothing is left to remove, so no note either.
    assert_eq!(file_named(dir.path(), ".export_note"), None);
}

/// R11: import failure leaves no temp file behind.
#[tokio::test]
async fn test_import_cleans_up_temp_file_on_failure() {
    let dir = tempdir().expect("tempdir");
    create_test_db(&dir.path().join("patient_manager.db")).await;

    let db = Database::new(dir.path().to_path_buf(), false)
        .await
        .expect("Database::new");

    // Invalid gzip triggers failure during decompression
    let bad_backup = dir.path().join("bad.db.gz");
    fs::write(&bad_backup, b"not gzip").unwrap();

    let result = stage_import(&db, bad_backup.to_str().unwrap()).await;

    assert!(
        matches!(result, Err(DbBackupFailure::Failed)),
        "invalid gzip should be Failed, got {result:?}"
    );
    let left = file_named(dir.path(), "tmp_import");
    assert_eq!(left, None, "temp import file should be removed on failure");
}

/// Two restores at once: the second must not write the file the first has checked.
#[tokio::test]
async fn a_restore_leaves_the_temporary_file_of_another_alone() {
    let dir = tempdir().expect("tempdir");
    let db = Database::new(dir.path().to_path_buf(), false)
        .await
        .expect("Database::new");
    let backup = dir.path().join("backup.db.gz");
    export(&db, backup.to_str().unwrap()).await.expect("export");
    let other = temp_import_path(dir.path());
    fs::write(&other, b"checked by another restore").unwrap();

    stage_import(&db, backup.to_str().unwrap())
        .await
        .expect("import");

    let kept = fs::read(&other).expect("the other restore's file");
    assert_eq!(kept, b"checked by another restore");
}
