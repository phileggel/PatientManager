use anyhow::{Context, Result};
use sha2::{Digest, Sha384};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePool, SqlitePoolOptions, SqliteSynchronous};
use sqlx::{ConnectOptions, Connection};
use std::collections::HashSet;
use std::fs;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;

use super::export_leftover;
use crate::BACKEND;

pub(super) const DATABASE_FILENAME: &str = "patient_manager.db";

/// What the name of the file a restore decompresses to holds.
const IMPORT_TEMP_SUFFIX: &str = ".tmp_import";

/// What the name of the file an export copies the database to holds.
const EXPORT_TEMP_SUFFIX: &str = ".tmp_export";

/// Where one restore decompresses the backup, in `folder`: a file of its own, so that
/// another restore never writes to it between its check and its staging.
pub(super) fn temp_import_path(folder: &Path) -> PathBuf {
    let id = uuid::Uuid::new_v4().simple();
    folder.join(format!("{DATABASE_FILENAME}.{id}{IMPORT_TEMP_SUFFIX}"))
}

/// Where one export copies the database before compressing it, in `folder`: a file of its
/// own, as the copy refuses a file that exists.
pub(super) fn temp_export_path(folder: &Path) -> PathBuf {
    let id = uuid::Uuid::new_v4().simple();
    folder.join(format!("{DATABASE_FILENAME}.{id}{EXPORT_TEMP_SUFFIX}"))
}

/// Resolve the pending-import file path that corresponds to a live database
/// path. The pending file is staged in `db_path`'s parent (NOT in
/// `app_data_dir`), so a `PATIENT_MANAGER_E2E_DB` redirect that moves the
/// database also moves the pending lookup — keeping the import staging path
/// (`db_backup::stage_import`) and the startup lookup in sync.
pub(super) fn pending_path_for(db_path: &Path) -> PathBuf {
    db_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(format!("{DATABASE_FILENAME}.pending"))
}

/// Where the database file lives. `e2e_override` is the value of
/// `PATIENT_MANAGER_E2E_DB`, which the E2E suite sets to point the app at an
/// ephemeral database. It is honoured in a debug build only: the E2E binary is
/// one (`tauri build --debug`), and a shipped binary must not let an
/// environment variable move the database away from the user's data.
fn db_path_for(app_data_dir: &Path, e2e_override: Option<String>, debug_build: bool) -> PathBuf {
    match e2e_override {
        Some(e2e_path) if debug_build => PathBuf::from(e2e_path),
        _ => app_data_dir.join(DATABASE_FILENAME),
    }
}

/// Whether start-up deletes the database first. `requested` is what
/// `RESET_DATABASE` asked (`just dev --reset-db` sets it). It is honoured in a
/// debug build only: a shipped binary has no use for it, and the loss would be
/// the user's data.
fn reset_allowed(requested: bool, debug_build: bool) -> bool {
    requested && debug_build
}

/// A repair of its own tables that a bounded context runs on a database before
/// the migrations, once the pre-migration backup is taken (BE-27). Rows it cannot
/// repair, it may log instead: which would fail and why, without patient data. A step that fails
/// stops the start: the migrations do not run on a database it left unrepaired.
pub type PreMigrationStep =
    for<'a> fn(&'a SqlitePool) -> Pin<Box<dyn Future<Output = Result<()>> + Send + 'a>>;

/// DGR-040 — the step of the start at which the database could not be made ready.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DatabaseStartStage {
    PendingImport,
    Open,
    Backup,
    ChecksumRepair,
    Repair,
    Migration,
}

/// DGR-041 — why the database could not be made ready at start.
#[derive(Debug, thiserror::Error)]
#[error("the database could not be made ready ({stage:?})")]
pub struct DatabaseStartError {
    pub stage: DatabaseStartStage,
    /// A migration's version, when the stage is `Migration` and sqlx named it.
    pub migration_version: Option<i64>,
    pub migration_description: Option<String>,
    /// DGR-042 — the backup beside the database was saved before the failure.
    pub backup_taken: bool,
    #[source]
    source: anyhow::Error,
}

impl DatabaseStartError {
    fn at(stage: DatabaseStartStage, backup_taken: bool) -> impl FnOnce(anyhow::Error) -> Self {
        move |source| Self {
            stage,
            migration_version: None,
            migration_description: None,
            backup_taken,
            source,
        }
    }

    /// DGR-041 — the error's first cause only: the database's or the file
    /// system's text, never an outer message that can carry a path.
    pub fn first_cause(&self) -> String {
        self.source.root_cause().to_string()
    }
}

/// Database manager for patient operations
pub struct Database {
    pool: SqlitePool,
    db_path: PathBuf,
}

/// Puts in place the database `import_database` staged, if any (R10/R11).
fn apply_pending_import(db_path: &Path) -> Result<(), DatabaseStartError> {
    let pending_path = pending_path_for(db_path);
    if pending_path.exists() {
        tracing::info!(
            target: BACKEND,
            "Pending database import found — replacing active database before opening"
        );
        fs::rename(&pending_path, db_path)
            .with_context(|| "Failed to apply pending database import")
            .map_err(DatabaseStartError::at(
                DatabaseStartStage::PendingImport,
                false,
            ))?;
        tracing::info!(target: BACKEND, "Pending database import applied successfully");
    }
    Ok(())
}

/// Removes what an export or a restore the application did not survive left: a copy of the
/// user's data (DBB-012). Neither runs at start-up. One that cannot be removed does not stop
/// the start.
fn remove_unfinished_copies(db_path: &Path) {
    let folder = db_path.parent().unwrap_or_else(|| Path::new("."));
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        // A first start: the folder may not exist yet.
        Err(e) => {
            tracing::warn!(target: BACKEND, error = %e, "Cannot look for unfinished exports and imports");
            return;
        }
    };
    export_leftover::remove_leftovers(folder);
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        // Not only at its end: SQLite's own files beside a copy add theirs (`-journal`).
        let is_temporary = name.contains(IMPORT_TEMP_SUFFIX) || name.contains(EXPORT_TEMP_SUFFIX);
        if name.starts_with(DATABASE_FILENAME) && is_temporary {
            if let Err(e) = fs::remove_file(entry.path()) {
                tracing::warn!(target: BACKEND, error = %e, "Cannot remove an unfinished export or import");
            }
        }
    }
}

/// Deletes the database a developer asked to start without.
fn delete_for_reset(db_path: &Path) -> Result<(), DatabaseStartError> {
    tracing::warn!(target: BACKEND, "RESET_DATABASE is set - deleting existing database");
    if db_path.exists() {
        fs::remove_file(db_path)
            .with_context(|| "Failed to delete database")
            .map_err(DatabaseStartError::at(DatabaseStartStage::Open, false))?;
        tracing::info!(target: BACKEND, "Database deleted successfully");
    } else {
        tracing::info!(target: BACKEND, "Database does not exist, skipping delete");
    }
    Ok(())
}

impl Database {
    pub async fn new(app_data_dir: PathBuf, is_db_reset: bool) -> Result<Self> {
        Ok(Self::new_with_steps(app_data_dir, is_db_reset, &[]).await?)
    }

    /// `new`, with the repairs to run before the migrations.
    pub async fn new_with_steps(
        app_data_dir: PathBuf,
        is_db_reset: bool,
        pre_migration_steps: &[PreMigrationStep],
    ) -> Result<Self, DatabaseStartError> {
        use DatabaseStartStage as Stage;

        let db_path = db_path_for(
            &app_data_dir,
            std::env::var("PATIENT_MANAGER_E2E_DB").ok(),
            cfg!(debug_assertions),
        );

        apply_pending_import(&db_path)?;
        remove_unfinished_copies(&db_path);

        if reset_allowed(is_db_reset, cfg!(debug_assertions)) {
            delete_for_reset(&db_path)?;
        }

        tracing::trace!(target: BACKEND, "Connecting to database");

        let connect_options = SqliteConnectOptions::new()
            .filename(&db_path)
            .create_if_missing(true)
            .foreign_keys(true)
            .disable_statement_logging();

        let pool = SqlitePoolOptions::new()
            .max_connections(5)
            .connect_with(connect_options)
            .await
            .context("Failed to open the database")
            .map_err(DatabaseStartError::at(Stage::Open, false))?;

        tracing::trace!(target: BACKEND, "Database connection pool created");

        let db = Database {
            pool,
            db_path: db_path.clone(),
        };

        let is_new = holds_nothing(&db.pool)
            .await
            .context("Failed to read the database")
            .map_err(DatabaseStartError::at(Stage::Open, false))?;

        // Snapshot the current database before mutating it, so a failed
        // migration or heal can be rolled back by restoring the backup file.
        // Skipped on fresh installs and when no migrations are pending.
        let backup_taken = backup_db_if_migrations_pending(&db.pool, &db.db_path)
            .await
            .with_context(|| "Failed to back up database before migration")
            // A failed backup is no backup.
            .map_err(DatabaseStartError::at(Stage::Backup, false))?;

        // Heal CRLF→LF migration checksum drift from binaries built with
        // git core.autocrlf=true (e.g. v0.14.0 built on Windows). Must run
        // before sqlx::migrate! to prevent VersionMismatch panic at startup.
        heal_crlf_checksum_drift(&db.pool)
            .await
            .with_context(|| "Failed to heal migration checksums")
            .map_err(DatabaseStartError::at(Stage::ChecksumRepair, backup_taken))?;

        for step in pre_migration_steps {
            step(&db.pool)
                .await
                .with_context(|| "A repair before the migrations failed")
                .map_err(DatabaseStartError::at(Stage::Repair, backup_taken))?;
        }

        // Apply database migrations on a dedicated connection with foreign-key
        // enforcement DISABLED (gh#67).
        //
        // SQLite cannot rebuild a *parent* table (e.g. `procedure`, referenced
        // by `fund_payment_line`) while foreign keys are enforced: the standard
        // rebuild recipe (CREATE new → copy → DROP old → RENAME) must run with
        // `PRAGMA foreign_keys = OFF`. `defer_foreign_keys = ON` is NOT a
        // substitute — `DROP TABLE` on the parent increments the deferred
        // violation counter once per child row and recreating the table never
        // clears it, so COMMIT fails (code 787) even when the data is fully
        // consistent (`20260524` crashed every DB that had any reconciled
        // payment). `PRAGMA foreign_keys` is a no-op inside sqlx's per-migration
        // transaction, so enforcement must be off on the *connection* before
        // migrate runs — hence a dedicated connection rather than the
        // FK-enforcing runtime pool.
        //
        // IMPORTANT: When creating a new migration:
        // 1. Create the migration file in src-tauri/migrations/ (format: YYYYMMDD_description.sql)
        // 2. Run `cd src-tauri && sqlx database setup` to apply migrations to dev database
        // 3. This ensures SQLx compile-time verification works correctly
        tracing::info!(target: BACKEND, "Running database migrations");
        let mut migrate_conn = migration_options(&db_path, is_new)
            .connect()
            .await
            .with_context(|| "Failed to open migration connection")
            .map_err(DatabaseStartError::at(Stage::Migration, backup_taken))?;
        let migrator = sqlx::migrate!("./migrations");
        if let Err(e) = migrator.run(&mut migrate_conn).await {
            let migration_version = failed_migration_version(&e);
            let migration_description = migration_version.and_then(|version| {
                migrator
                    .iter()
                    .find(|m| m.version == version)
                    .map(|m| m.description.to_string())
            });
            tracing::error!(
                target: BACKEND,
                migration_version = ?migration_version,
                "A database migration failed"
            );
            return Err(DatabaseStartError {
                stage: Stage::Migration,
                migration_version,
                migration_description,
                backup_taken,
                source: anyhow::Error::new(e).context("sqlx::migrate! failed"),
            });
        }

        // Enforcement was off during migration, so verify referential
        // integrity afterward. Real dangling rows (e.g. from an imported
        // database) are surfaced here rather than silently trusted — non-fatal,
        // so a dirty import never blocks startup.
        let violations: Vec<(String, Option<i64>, String, i64)> =
            sqlx::query_as("PRAGMA foreign_key_check")
                .fetch_all(&mut migrate_conn)
                .await
                .unwrap_or_default();
        if !violations.is_empty() {
            tracing::error!(
                target: BACKEND,
                violation_rows = violations.len(),
                "Post-migration foreign-key violations detected — database has dangling references"
            );
        }
        migrate_conn
            .close()
            .await
            .with_context(|| "Failed to close migration connection")
            .map_err(DatabaseStartError::at(Stage::Migration, backup_taken))?;
        if is_new {
            flush_to_disk(&db_path)
                .context("Failed to flush the new database to disk")
                .map_err(DatabaseStartError::at(Stage::Migration, backup_taken))?;
        }
        tracing::info!(target: BACKEND, "Database migrations applied");

        Ok(db)
    }

    pub fn get_pool(&self) -> &SqlitePool {
        &self.pool
    }

    pub fn get_path(&self) -> &PathBuf {
        &self.db_path
    }
}

/// Whether the database was just created: no table yet, so nothing to lose.
async fn holds_nothing(pool: &SqlitePool) -> Result<bool> {
    let objects: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sqlite_master")
        .fetch_one(pool)
        .await?;
    Ok(objects == 0)
}

/// The connection the migrations run on, foreign keys off (gh#67).
///
/// SQLite waits for the disk several times per migration. A database that holds
/// data needs it; a new one applies them all in a row while the window is still
/// empty (2.5 s in the median on a Windows runner, more on a slow disk: #863),
/// so it is flushed once, when they are done (`flush_to_disk`).
fn migration_options(db_path: &Path, is_new: bool) -> SqliteConnectOptions {
    let options = SqliteConnectOptions::new()
        .filename(db_path)
        .foreign_keys(false)
        .disable_statement_logging();
    if is_new {
        options.synchronous(SqliteSynchronous::Off)
    } else {
        options
    }
}

/// Wait until the file is on the disk. Windows flushes only a file open for writing.
fn flush_to_disk(db_path: &Path) -> std::io::Result<()> {
    fs::OpenOptions::new().write(true).open(db_path)?.sync_all()
}

/// Snapshot the database file as a sibling backup before any migration step
/// mutates it, so the user can roll back to the prior version simply by
/// restoring the file. The backup is skipped when:
///   - the migration tracking table is missing (fresh install — nothing to lose)
///   - no migrations are pending (binary is up-to-date with the on-disk schema)
///
/// Backups accumulate in the same directory as the live DB with the format
/// `patient_manager.backup-pre-v{NEW_VERSION}-{YYYYMMDD-HHMMSS}.db`. Old
/// backups are intentionally not auto-pruned — the user owns retention.
///
/// Uses SQLite's `VACUUM INTO` for an atomic, transactionally consistent
/// snapshot that doesn't depend on journal mode (WAL/DELETE/etc.).
async fn backup_db_if_migrations_pending(pool: &SqlitePool, db_path: &Path) -> Result<bool> {
    let table_exists: Option<String> = sqlx::query_scalar(
        "SELECT name FROM sqlite_master WHERE type = 'table' AND name = '_sqlx_migrations'",
    )
    .fetch_optional(pool)
    .await?;
    if table_exists.is_none() {
        return Ok(false);
    }

    let applied: Vec<i64> =
        sqlx::query_scalar("SELECT version FROM _sqlx_migrations WHERE success = 1")
            .fetch_all(pool)
            .await?;
    let applied: HashSet<i64> = applied.into_iter().collect();
    let migrator = sqlx::migrate!("./migrations");
    let pending: Vec<i64> = migrator
        .iter()
        .map(|m| m.version)
        .filter(|v| !applied.contains(v))
        .collect();
    if pending.is_empty() {
        return Ok(false);
    }

    let target_version = env!("CARGO_PKG_VERSION");
    let timestamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let backup_path = db_path.with_file_name(format!(
        "patient_manager.backup-pre-v{target_version}-{timestamp}.db"
    ));

    tracing::info!(
        target: BACKEND,
        pending_migrations = ?pending,
        backup_path = %backup_path.display(),
        "Backing up database before applying migrations"
    );

    let target = backup_path
        .to_str()
        .context("the backup path is not valid UTF-8")?;
    sqlx::query("VACUUM INTO ?")
        .bind(target)
        .execute(pool)
        .await
        .with_context(|| {
            format!(
                "VACUUM INTO failed for backup path {}",
                backup_path.display()
            )
        })?;

    tracing::info!(
        target: BACKEND,
        backup_path = %backup_path.display(),
        "Database backup complete"
    );
    Ok(true)
}

/// The migration a failed run names, when sqlx names one.
fn failed_migration_version(err: &sqlx::migrate::MigrateError) -> Option<i64> {
    use sqlx::migrate::MigrateError as E;
    match err {
        E::ExecuteMigration(_, version)
        | E::VersionMissing(version)
        | E::VersionMismatch(version)
        | E::VersionNotPresent(version)
        | E::VersionTooOld(version, _)
        | E::VersionTooNew(version, _)
        | E::Dirty(version) => Some(*version),
        _ => None,
    }
}

/// Heal CRLF→LF migration checksum drift introduced by binaries built with
/// `core.autocrlf=true` (e.g. v0.14.0 on Windows). SQLx hashes raw migration
/// file bytes, so a CRLF build embeds different checksums than a later LF
/// build, and `sqlx::migrate!` aborts with VersionMismatch on upgrade.
///
/// For each compiled-in migration whose stored checksum equals the SHA-384
/// of the same SQL with CRLF endings, rewrite the stored checksum to the LF
/// value. Other mismatches are left untouched so `sqlx::migrate!` can surface
/// a real error.
async fn heal_crlf_checksum_drift(pool: &SqlitePool) -> Result<()> {
    let table_exists: Option<String> = sqlx::query_scalar(
        "SELECT name FROM sqlite_master WHERE type = 'table' AND name = '_sqlx_migrations'",
    )
    .fetch_optional(pool)
    .await?;
    if table_exists.is_none() {
        return Ok(());
    }

    let migrator = sqlx::migrate!("./migrations");
    for m in migrator.iter() {
        let version = m.version;
        let lf_checksum: &[u8] = &m.checksum;

        let stored: Option<(Vec<u8>, i64)> =
            sqlx::query_as("SELECT checksum, success FROM _sqlx_migrations WHERE version = ?")
                .bind(version)
                .fetch_optional(pool)
                .await?;
        let Some((stored_checksum, success)) = stored else {
            continue;
        };
        if stored_checksum == lf_checksum || success == 0 {
            continue;
        }

        let crlf_sql: String = m.sql.as_str().replace("\r\n", "\n").replace('\n', "\r\n");
        let crlf_checksum = Sha384::digest(crlf_sql.as_bytes()).to_vec();
        if stored_checksum == crlf_checksum {
            tracing::warn!(
                target: BACKEND,
                version,
                description = %m.description,
                "Healing CRLF→LF migration checksum drift (legacy autocrlf build)"
            );
            sqlx::query("UPDATE _sqlx_migrations SET checksum = ? WHERE version = ?")
                .bind(lf_checksum)
                .bind(version)
                .execute(pool)
                .await?;
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "db_tests.rs"]
mod tests;
