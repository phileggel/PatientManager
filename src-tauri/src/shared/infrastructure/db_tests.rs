use super::*;
use crate::shared::infrastructure::export_leftover::ExportNote;
use crate::shared::infrastructure::secure_path;
use sqlx::sqlite::SqlitePoolOptions;
use sqlx::AssertSqlSafe;

async fn fresh_pool() -> SqlitePool {
    SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap()
}

async fn seed_migrations_table(pool: &SqlitePool) {
    sqlx::query(
        r#"CREATE TABLE _sqlx_migrations (
                version INTEGER PRIMARY KEY,
                description TEXT NOT NULL,
                installed_on TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
                success BOOLEAN NOT NULL,
                checksum BLOB NOT NULL,
                execution_time BIGINT NOT NULL
            )"#,
    )
    .execute(pool)
    .await
    .unwrap();
}

fn crlf_checksum(sql: &str) -> Vec<u8> {
    let crlf = sql.replace("\r\n", "\n").replace('\n', "\r\n");
    Sha384::digest(crlf.as_bytes()).to_vec()
}

#[tokio::test]
async fn heal_rewrites_crlf_to_lf() {
    let pool = fresh_pool().await;
    seed_migrations_table(&pool).await;
    let migrator = sqlx::migrate!("./migrations");
    for m in migrator.iter() {
        sqlx::query(
                "INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time) VALUES (?, ?, 1, ?, 0)",
            )
            .bind(m.version)
            .bind(&*m.description)
            .bind(crlf_checksum(m.sql.as_str()))
            .execute(&pool)
            .await
            .unwrap();
    }

    heal_crlf_checksum_drift(&pool).await.unwrap();

    for m in migrator.iter() {
        let stored: Vec<u8> =
            sqlx::query_scalar("SELECT checksum FROM _sqlx_migrations WHERE version = ?")
                .bind(m.version)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(stored, &m.checksum[..], "version {}", m.version);
    }
}

#[tokio::test]
async fn heal_is_noop_when_checksums_already_lf() {
    let pool = fresh_pool().await;
    seed_migrations_table(&pool).await;
    let migrator = sqlx::migrate!("./migrations");
    for m in migrator.iter() {
        sqlx::query(
                "INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time) VALUES (?, ?, 1, ?, 0)",
            )
            .bind(m.version)
            .bind(&*m.description)
            .bind(&m.checksum[..])
            .execute(&pool)
            .await
            .unwrap();
    }

    heal_crlf_checksum_drift(&pool).await.unwrap();

    for m in migrator.iter() {
        let stored: Vec<u8> =
            sqlx::query_scalar("SELECT checksum FROM _sqlx_migrations WHERE version = ?")
                .bind(m.version)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(stored, &m.checksum[..]);
    }
}

#[tokio::test]
async fn heal_leaves_unrelated_drift_alone() {
    let pool = fresh_pool().await;
    seed_migrations_table(&pool).await;
    let migrator = sqlx::migrate!("./migrations");
    let m = migrator.iter().next().unwrap();
    let bogus = vec![0xAAu8; 48];
    sqlx::query(
            "INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time) VALUES (?, ?, 1, ?, 0)",
        )
        .bind(m.version)
        .bind(&*m.description)
        .bind(&bogus)
        .execute(&pool)
        .await
        .unwrap();

    heal_crlf_checksum_drift(&pool).await.unwrap();

    let stored: Vec<u8> =
        sqlx::query_scalar("SELECT checksum FROM _sqlx_migrations WHERE version = ?")
            .bind(m.version)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(stored, bogus);
}

#[tokio::test]
async fn heal_skips_when_table_missing() {
    let pool = fresh_pool().await;
    heal_crlf_checksum_drift(&pool).await.unwrap();
}

async fn pool_at(path: &Path) -> SqlitePool {
    let opts = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(true);
    SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(opts)
        .await
        .unwrap()
}

fn count_backups(dir: &Path) -> usize {
    std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with("patient_manager.backup-pre-v")
        })
        .count()
}

#[tokio::test]
async fn backup_skipped_when_no_tracking_table() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("patient_manager.db");
    let pool = pool_at(&db_path).await;
    backup_db_if_migrations_pending(&pool, &db_path)
        .await
        .unwrap();
    assert_eq!(count_backups(dir.path()), 0);
}

#[tokio::test]
async fn backup_skipped_when_no_pending_migrations() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("patient_manager.db");
    let pool = pool_at(&db_path).await;
    seed_migrations_table(&pool).await;
    let migrator = sqlx::migrate!("./migrations");
    for m in migrator.iter() {
        sqlx::query(
                "INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time) VALUES (?, ?, 1, ?, 0)",
            )
            .bind(m.version)
            .bind(&*m.description)
            .bind(&m.checksum[..])
            .execute(&pool)
            .await
            .unwrap();
    }
    backup_db_if_migrations_pending(&pool, &db_path)
        .await
        .unwrap();
    assert_eq!(count_backups(dir.path()), 0);
}

/// Regression: in production mode (no env var) the pending-path lookup
/// must resolve under `app_data_dir`, identical to pre-fix behavior.
#[test]
fn pending_path_resolves_under_db_parent_in_production_mode() {
    let app_data = PathBuf::from("/var/lib/PatientManager");
    let db_path = app_data.join(DATABASE_FILENAME);

    assert_eq!(
        pending_path_for(&db_path),
        PathBuf::from("/var/lib/PatientManager/patient_manager.db.pending"),
    );
}

/// Regression: in E2E mode (`PATIENT_MANAGER_E2E_DB` set) the pending-path
/// lookup follows the redirected DB location — must match what
/// `db_backup::stage_import` writes.
#[test]
fn pending_path_follows_db_redirect_in_e2e_mode() {
    let e2e_db = PathBuf::from("/tmp/release-smoke.db");

    assert_eq!(
        pending_path_for(&e2e_db),
        PathBuf::from("/tmp/patient_manager.db.pending"),
    );
}

#[test]
fn debt_036_a_debug_build_resets_when_asked() {
    assert!(reset_allowed(true, true));
}

#[test]
fn debt_036_a_shipped_build_never_resets() {
    assert!(!reset_allowed(true, false));
}

#[test]
fn debt_036_nothing_resets_unless_asked() {
    for debug_build in [true, false] {
        assert!(!reset_allowed(false, debug_build));
    }
}

#[test]
fn debt_028_a_debug_build_follows_the_e2e_override() {
    let app_data = PathBuf::from("/var/lib/PatientManager");

    assert_eq!(
        db_path_for(&app_data, Some("/tmp/e2e.db".to_string()), true),
        PathBuf::from("/tmp/e2e.db"),
    );
}

#[test]
fn debt_028_a_release_build_ignores_the_e2e_override() {
    let app_data = PathBuf::from("/var/lib/PatientManager");

    assert_eq!(
        db_path_for(&app_data, Some("/tmp/e2e.db".to_string()), false),
        app_data.join(DATABASE_FILENAME),
    );
}

#[test]
fn debt_028_without_an_override_the_database_is_under_the_app_data_folder() {
    let app_data = PathBuf::from("/var/lib/PatientManager");

    for debug_build in [true, false] {
        assert_eq!(
            db_path_for(&app_data, None, debug_build),
            app_data.join(DATABASE_FILENAME),
        );
    }
}

/// Edge: `db_path` without a parent (root-level) falls back to `.`,
/// preserving the function's total-function shape (never panics).
#[test]
fn pending_path_falls_back_to_cwd_when_db_has_no_parent() {
    let db_path = PathBuf::from("patient_manager.db");

    assert_eq!(
        pending_path_for(&db_path),
        PathBuf::from("patient_manager.db.pending"),
    );
}

#[tokio::test]
async fn backup_created_when_migrations_pending() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("patient_manager.db");
    let pool = pool_at(&db_path).await;
    seed_migrations_table(&pool).await;
    // Mark only the first migration as applied; the rest are pending.
    let migrator = sqlx::migrate!("./migrations");
    let first = migrator.iter().next().unwrap();
    sqlx::query(
            "INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time) VALUES (?, ?, 1, ?, 0)",
        )
        .bind(first.version)
        .bind(&*first.description)
        .bind(&first.checksum[..])
        .execute(&pool)
        .await
        .unwrap();

    backup_db_if_migrations_pending(&pool, &db_path)
        .await
        .unwrap();
    assert_eq!(count_backups(dir.path()), 1);
}

// ─── gh#67: parent-table rebuild must run with foreign_keys OFF ─────────

/// Single in-memory connection with FK enforcement on/off, mirroring how
/// the app opens its migration connection (`foreign_keys = false`) vs its
/// runtime pool (`true`).
async fn mem_conn(fk: bool) -> sqlx::SqliteConnection {
    SqliteConnectOptions::new()
        .in_memory(true)
        .foreign_keys(fk)
        .connect()
        .await
        .unwrap()
}

/// Apply the real migrations up to and including 20260523 — the schema
/// state a DB is in right before the failing rebuild.
async fn migrate_to_523(conn: &mut sqlx::SqliteConnection) {
    for m in sqlx::migrate!("./migrations").iter() {
        if m.version > 20260523 {
            break;
        }
        sqlx::raw_sql(m.sql.clone())
            .execute(&mut *conn)
            .await
            .unwrap();
    }
}

/// Seed a `procedure` parent with a `fund_payment_line` child — the row
/// shape (a reconciled payment) that trips the deferred-FK counter on DROP.
async fn seed_parent_with_child(conn: &mut sqlx::SqliteConnection) {
    sqlx::raw_sql(
        "INSERT INTO fund (id, fund_identifier, name) VALUES ('F1','f1','Fund 1');\
             INSERT INTO patient (id, is_anonymous) VALUES ('P1',0);\
             INSERT INTO procedure (id, patient_id, fund_id, procedure_type_id, procedure_date) \
                 VALUES ('PR1','P1','F1','import-pdf','2026-01-01');\
             INSERT INTO fund_payment_group (id, fund_id, payment_date, total_amount) \
                 VALUES ('G1','F1','2026-01-05',1000);\
             INSERT INTO fund_payment_line (id, fund_payment_group_id, procedure_id) \
                 VALUES ('L1','G1','PR1');",
    )
    .execute(&mut *conn)
    .await
    .unwrap();
}

/// Run the real 20260524 migration inside one transaction (as sqlx does),
/// honoring the connection's foreign_keys setting. The migration file's own
/// `PRAGMA defer_foreign_keys = ON` is included verbatim.
async fn run_migration_524(conn: &mut sqlx::SqliteConnection) -> Result<(), sqlx::Error> {
    let migrator = sqlx::migrate!("./migrations");
    let m = migrator
        .iter()
        .find(|m| m.version == 20260524)
        .expect("20260524 present");
    let clean: String = m
        .sql
        .as_str()
        .lines()
        .filter(|l| !l.trim_start().starts_with("--"))
        .collect::<Vec<_>>()
        .join("\n");
    sqlx::query("BEGIN").execute(&mut *conn).await?;
    for stmt in clean.split(';') {
        let s = stmt.trim();
        if !s.is_empty() {
            sqlx::query(AssertSqlSafe(s.to_owned()))
                .execute(&mut *conn)
                .await?;
        }
    }
    sqlx::query("COMMIT").execute(&mut *conn).await?;
    Ok(())
}

/// The fix: with FK enforcement OFF, the parent-table rebuild commits even
/// when a child row references it, and the data stays consistent.
#[tokio::test]
async fn parent_rebuild_succeeds_with_fk_off() {
    let mut conn = mem_conn(false).await;
    migrate_to_523(&mut conn).await;
    seed_parent_with_child(&mut conn).await;

    run_migration_524(&mut conn)
        .await
        .expect("rebuild must commit with foreign_keys off");

    let viol: Vec<(String, Option<i64>, String, i64)> = sqlx::query_as("PRAGMA foreign_key_check")
        .fetch_all(&mut conn)
        .await
        .unwrap();
    assert!(viol.is_empty(), "data consistent after rebuild: {viol:?}");
}

/// The bug (gh#67): with FK enforcement ON, dropping the parent `procedure`
/// while a child row exists trips the deferred-violation counter and COMMIT
/// fails — even though the data is perfectly consistent.
#[tokio::test]
async fn parent_rebuild_under_enforced_fk_fails_with_child() {
    let mut conn = mem_conn(true).await;
    migrate_to_523(&mut conn).await;
    seed_parent_with_child(&mut conn).await;

    let result = run_migration_524(&mut conn).await;
    assert!(
        result.is_err(),
        "FK-enforced rebuild of a parent that has children must fail (the gh#67 crash)"
    );
}

/// Why CI never caught it: with no child row, even the FK-enforced rebuild
/// commits — the failure requires a `fund_payment_line` referencing the
/// table, which clean test/fresh databases never have.
#[tokio::test]
async fn parent_rebuild_under_enforced_fk_succeeds_without_children() {
    let mut conn = mem_conn(true).await;
    migrate_to_523(&mut conn).await;
    sqlx::raw_sql(
        "INSERT INTO patient (id, is_anonymous) VALUES ('P1',0);\
             INSERT INTO procedure (id, patient_id, procedure_type_id, procedure_date) \
                 VALUES ('PR1','P1','import-pdf','2026-01-01');",
    )
    .execute(&mut conn)
    .await
    .unwrap();

    run_migration_524(&mut conn)
        .await
        .expect("no child row → even FK-enforced rebuild commits");
}

/// Standing adversarial-migration net (gh#67 class): freeze a populated
/// database at the 20260523 schema — a parent row WITH a child reference,
/// plus a NULL in the column 20260524 tightens to NOT NULL — then replay
/// every later migration in order on an FK-off connection, mirroring the
/// runner policy in `Database::new`. New migration files join the replay
/// automatically; this fails the build if any of them cannot handle
/// populated data, instead of shipping a startup crash to real databases.
#[tokio::test]
async fn later_migrations_replay_on_populated_db() {
    let mut conn = mem_conn(false).await;
    migrate_to_523(&mut conn).await;
    seed_parent_with_child(&mut conn).await;

    for m in sqlx::migrate!("./migrations").iter() {
        // Frozen at the last schema before the first parent-rebuild
        // migration (the seed helpers target this version). Advance the
        // floor only together with the seed shape.
        if m.version <= 20260523 {
            continue;
        }
        sqlx::raw_sql(m.sql.clone())
            .execute(&mut conn)
            .await
            .unwrap_or_else(|e| panic!("migration {} failed on populated DB: {e}", m.version));
    }

    let viol: Vec<(String, Option<i64>, String, i64)> = sqlx::query_as("PRAGMA foreign_key_check")
        .fetch_all(&mut conn)
        .await
        .expect("PRAGMA foreign_key_check query failed");
    assert!(
        viol.is_empty(),
        "FK violations after forward replay: {viol:?}"
    );

    let procedures: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM procedure")
        .fetch_one(&mut conn)
        .await
        .expect("SELECT COUNT(*) FROM procedure failed");
    let lines: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM fund_payment_line")
        .fetch_one(&mut conn)
        .await
        .expect("SELECT COUNT(*) FROM fund_payment_line failed");
    assert_eq!(
        (procedures, lines),
        (1, 1),
        "seeded rows must survive every rebuild"
    );

    let billed: Option<i64> =
        sqlx::query_scalar("SELECT billed_amount FROM procedure WHERE id = 'PR1'")
            .fetch_one(&mut conn)
            .await
            .expect("SELECT billed_amount failed");
    assert!(
        billed.is_some(),
        "20260524 must backfill billed_amount to non-NULL"
    );
}

fn failing_step(_pool: &SqlitePool) -> Pin<Box<dyn Future<Output = Result<()>> + Send + '_>> {
    Box::pin(async { anyhow::bail!("the repair failed") })
}

fn marking_step(pool: &SqlitePool) -> Pin<Box<dyn Future<Output = Result<()>> + Send + '_>> {
    Box::pin(async move {
        // The migrations have not run yet: a new database holds no table.
        let tables: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'patient'",
        )
        .fetch_one(pool)
        .await?;
        anyhow::ensure!(tables == 0, "the step ran after the migrations");
        sqlx::query("CREATE TABLE step_ran (id INTEGER)")
            .execute(pool)
            .await?;
        Ok(())
    })
}

#[tokio::test]
async fn test_dgr_042_a_backup_is_made_only_while_migrations_are_pending() {
    let dir = tempfile::tempdir().unwrap();
    let db = Database::new(dir.path().to_path_buf(), false)
        .await
        .expect("a new database");

    let taken = backup_db_if_migrations_pending(db.get_pool(), db.get_path())
        .await
        .expect("the check runs");

    assert!(!taken, "nothing pending: no backup");
    sqlx::query(
        "DELETE FROM _sqlx_migrations WHERE version = (SELECT MAX(version) FROM _sqlx_migrations)",
    )
    .execute(db.get_pool())
    .await
    .unwrap();
    let taken = backup_db_if_migrations_pending(db.get_pool(), db.get_path())
        .await
        .expect("the backup is made");
    assert!(taken, "a migration pending: a backup");
}

#[tokio::test]
async fn test_732_a_pre_migration_step_runs_before_the_migrations() {
    let dir = tempfile::tempdir().unwrap();

    let db = Database::new_with_steps(dir.path().to_path_buf(), false, &[marking_step])
        .await
        .expect("the database opens");

    let ran: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'step_ran'",
    )
    .fetch_one(db.get_pool())
    .await
    .unwrap();
    assert_eq!(ran, 1);
}

#[tokio::test]
async fn test_732_a_failed_pre_migration_step_stops_the_start() {
    let dir = tempfile::tempdir().unwrap();

    let result = Database::new_with_steps(dir.path().to_path_buf(), false, &[failing_step]).await;

    let err = result.err().expect("the start stops");
    // DGR-041 — a new database: nothing to back up, the repair stage is named.
    assert_eq!(err.stage, DatabaseStartStage::Repair);
    assert_eq!(err.migration_version, None);
    assert!(!err.backup_taken);
}

/// #863 — only a database with nothing in it skips the disk's confirmation
/// while it migrates; one that holds data keeps it.
#[tokio::test]
async fn test_863_only_a_new_database_migrates_without_waiting_for_the_disk() {
    async fn waits_for_the_disk(path: &Path) -> bool {
        let pool = SqlitePoolOptions::new()
            .connect_with(
                SqliteConnectOptions::new()
                    .filename(path)
                    .create_if_missing(true),
            )
            .await
            .unwrap();
        let is_new = holds_nothing(&pool).await.unwrap();
        pool.close().await;
        let mut conn = migration_options(path, is_new).connect().await.unwrap();
        let synchronous: i64 = sqlx::query_scalar("PRAGMA synchronous")
            .fetch_one(&mut conn)
            .await
            .unwrap();
        synchronous != 0
    }
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("new.db");
    assert!(!waits_for_the_disk(&db_path).await);

    let migrated = Database::new(dir.path().to_path_buf(), false)
        .await
        .unwrap();

    assert!(waits_for_the_disk(migrated.get_path()).await);
}

/// A restore the application did not survive leaves a copy of the user's data behind.
#[tokio::test]
async fn the_next_start_removes_what_an_interrupted_restore_left() {
    let dir = tempfile::tempdir().expect("tempdir");
    let left = temp_import_path(dir.path());
    let unrelated = dir.path().join("patient_manager.backup-pre-v1.db");
    fs::write(&left, b"half a backup").unwrap();
    fs::write(&unrelated, b"kept").unwrap();

    Database::new(dir.path().to_path_buf(), false)
        .await
        .expect("Database::new");

    assert!(!left.exists(), "the unfinished restore is removed");
    assert!(unrelated.exists(), "any other file is kept");
}

/// #980 — nor an export: under the name a version before gave it, or its own, with the
/// files SQLite writes beside a copy.
#[tokio::test]
async fn r11_the_next_start_removes_what_an_interrupted_export_left() {
    let dir = tempfile::tempdir().expect("tempdir");
    let left = [
        dir.path().join("patient_manager.db.tmp_export"),
        temp_export_path(dir.path()),
        dir.path().join("patient_manager.db.1.tmp_export-journal"),
        dir.path().join("patient_manager.db.1.tmp_import-wal"),
    ];
    for path in &left {
        fs::write(path, b"a copy of the database").unwrap();
    }

    Database::new(dir.path().to_path_buf(), false)
        .await
        .expect("Database::new");

    for path in left {
        assert!(!path.exists(), "{}", path.display());
    }
}

/// DBB-012 — nor in the folder chosen for the backup; DBB-014 — one that cannot be removed,
/// its folder missing, does not stop the start.
#[tokio::test]
async fn dbb_014_the_next_start_goes_on_past_a_leftover_it_cannot_reach() {
    let dir = tempfile::tempdir().expect("tempdir");
    let chosen = tempfile::tempdir().expect("tempdir");
    let reached = secure_path::temp_beside(&chosen.path().join("backup.gz")).expect("a name");
    let unreached = secure_path::temp_beside(&chosen.path().join("away").join("backup.gz"));
    fs::write(&reached, b"half a copy").expect("the leftover");
    for temp in [&unreached.expect("a name"), &reached] {
        ExportNote::write(dir.path(), temp).expect("the note");
    }

    Database::new(dir.path().to_path_buf(), false)
        .await
        .expect("the start goes on");

    assert!(!reached.exists());
}
