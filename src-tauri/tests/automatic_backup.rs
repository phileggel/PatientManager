//! The automatic backup on a real database and real folders (DBB-020 to DBB-031).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use chrono::{NaiveDate, NaiveDateTime};
use patient_manager_app::shared::event_bus::EventBus;
use patient_manager_app::shared::Database;
use patient_manager_app::use_cases::db_backup::{
    AutomaticBackupService, AutomaticBackupState, DbBackupError, DbBackupOrchestrator,
    ExportFailure,
};
use tempfile::TempDir;

/// What the computer remembers, beside the database.
const RECORD: &str = "patient_manager.db.automatic_backup.json";

struct Office {
    app_folder: TempDir,
    disk: TempDir,
    backup: Arc<AutomaticBackupService>,
}

fn at(day: u32, hour: u32) -> NaiveDateTime {
    let day = NaiveDate::from_ymd_opt(2026, 12, day).expect("a day");
    day.and_hms_opt(hour, 2, 0).expect("an hour")
}

async fn opened_in(app_folder: &TempDir) -> Arc<AutomaticBackupService> {
    let db = Database::new(app_folder.path().to_path_buf(), false)
        .await
        .expect("the database");
    Arc::new(AutomaticBackupService::new(
        Arc::new(db),
        Arc::new(EventBus::new()),
    ))
}

async fn office() -> Office {
    let app_folder = tempfile::tempdir().expect("the application's folder");
    let backup = opened_in(&app_folder).await;
    Office {
        app_folder,
        disk: tempfile::tempdir().expect("a disk"),
        backup,
    }
}

impl Office {
    fn folder(&self, name: &str) -> PathBuf {
        let folder = self.disk.path().join(name);
        fs::create_dir_all(&folder).expect("a folder");
        folder
    }

    /// What an opening at that time makes, the application closed since the last one.
    async fn open_at(&mut self, now: NaiveDateTime) -> AutomaticBackupState {
        self.backup = opened_in(&self.app_folder).await;
        self.backup.retry(now).await
    }

    async fn export_over(&self, file: &Path) {
        let db = Database::new(self.app_folder.path().to_path_buf(), false).await;
        let export =
            DbBackupOrchestrator::new(Arc::new(db.expect("the database")), self.backup.clone());
        export.keep_export_file(file).await.expect("picked");
        export.export_database().await.expect("exported");
    }
}

fn names(folder: &Path) -> Vec<String> {
    let entries = fs::read_dir(folder).expect("the folder");
    let mut names: Vec<_> = entries
        .map(|e| {
            e.expect("a file")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    names
}

#[tokio::test]
async fn dbb_020_one_backup_a_day_of_use() {
    let mut office = office().await;
    let folder = office.folder("Sauvegardes");
    let state = office.backup.choose_folder(folder.clone(), at(14, 9)).await;
    let state = state.expect("kept");
    assert_eq!(state.last_made_at, Some(at(14, 9)));

    office.open_at(at(14, 17)).await;
    let state = office.open_at(at(16, 8)).await;

    assert_eq!(state.last_made_at, Some(at(16, 8)));
    assert_eq!(
        names(&folder),
        [
            "PatientManager_auto_20261214_090200.db.gz",
            "PatientManager_auto_20261216_080200.db.gz"
        ]
    );
}

#[tokio::test]
async fn dbb_021_off_until_a_folder_is_chosen() {
    let mut office = office().await;
    let state = office.open_at(at(14, 9)).await;
    assert_eq!((state.is_on, state.folder), (false, None));

    let state = office.backup.set_on(true, at(14, 9)).await.expect("kept");
    assert!(!state.is_on);
}

#[tokio::test]
async fn dbb_s7_the_backups_pile_up() {
    let mut office = office().await;
    let folder = office.folder("Sauvegardes");
    let own = [
        "backup_20260301_100000.db.gz",
        "PatientManager_auto_20260301_100000.db.gz",
    ];
    for name in own {
        fs::write(folder.join(name), "hers").expect("her own backup");
    }
    let chosen = office.backup.choose_folder(folder.clone(), at(1, 9)).await;
    chosen.expect("kept");
    for day in 2..=12 {
        office.open_at(at(day, 9)).await;
    }

    let names = names(&folder);
    assert_eq!(names.len(), 12);
    assert!(own.iter().all(|own| names.iter().any(|name| name == own)));
    assert!(names.contains(&"PatientManager_auto_20261203_090200.db.gz".to_string()));
    assert!(!names.contains(&"PatientManager_auto_20261202_090200.db.gz".to_string()));
}

#[tokio::test]
async fn dbb_023_a_backup_the_user_deleted_counts_for_nothing() {
    let mut office = office().await;
    let folder = office.folder("Sauvegardes");
    let chosen = office.backup.choose_folder(folder.clone(), at(1, 9)).await;
    chosen.expect("kept");
    for day in 2..=10 {
        office.open_at(at(day, 9)).await;
    }
    fs::remove_file(folder.join("PatientManager_auto_20261205_090200.db.gz")).expect("deleted");

    office.open_at(at(11, 9)).await;

    let names = names(&folder);
    assert_eq!(names.len(), 10);
    assert_eq!(names[0], "PatientManager_auto_20261201_090200.db.gz");
}

#[tokio::test]
async fn dbb_s8_the_disk_is_not_plugged_in() {
    let mut office = office().await;
    let folder = office.folder("Disque");
    let chosen = office.backup.choose_folder(folder.clone(), at(14, 9)).await;
    chosen.expect("kept");
    let unplugged = office.disk.path().join("unplugged");
    fs::rename(&folder, &unplugged).expect("unplugged");

    let state = office.open_at(at(15, 9)).await;
    let failure = state.failure.expect("a failure");
    assert_eq!(
        (failure.reason, failure.at),
        (ExportFailure::FolderMissing, at(15, 9))
    );
    assert_eq!(names(&unplugged).len(), 1);

    fs::rename(&unplugged, &folder).expect("plugged in");
    let state = office.backup.retry(at(15, 10)).await;
    assert_eq!(
        (state.failure, state.last_made_at),
        (None, Some(at(15, 10)))
    );
    assert_eq!(names(&folder).len(), 2);
}

#[cfg(unix)]
#[tokio::test]
async fn dbb_025_a_folder_that_cannot_be_written() {
    use std::os::unix::fs::PermissionsExt;
    let office = office().await;
    let folder = office.folder("Lecture");
    let set = |mode| fs::set_permissions(&folder, fs::Permissions::from_mode(mode));
    set(0o500).expect("read only");

    let state = office.backup.choose_folder(folder.clone(), at(14, 9)).await;

    set(0o700).expect("writable again");
    let failure = state.expect("kept").failure.expect("a failure");
    assert_eq!(failure.reason, ExportFailure::NotWritable);
}

#[tokio::test]
async fn dbb_s9_another_folder_is_chosen() {
    let office = office().await;
    let (synced, key) = (office.folder("Synchro"), office.folder("Cle"));
    let first = office.backup.choose_folder(synced.clone(), at(14, 9)).await;
    first.expect("kept");

    let state = office.backup.choose_folder(key.clone(), at(14, 10)).await;

    let state = state.expect("kept");
    assert_eq!(state.last_made_at, Some(at(14, 10)));
    assert_eq!((names(&synced).len(), names(&key).len()), (1, 1));
    let back = office
        .backup
        .choose_folder(synced.clone(), at(14, 11))
        .await;
    back.expect("kept");
    assert_eq!(names(&synced).len(), 2);
}

#[tokio::test]
async fn dbb_s10_the_automatic_backup_is_turned_off() {
    let mut office = office().await;
    let folder = office.folder("Sauvegardes");
    let chosen = office.backup.choose_folder(folder.clone(), at(14, 9)).await;
    chosen.expect("kept");

    let off = office.backup.set_on(false, at(14, 10)).await.expect("kept");
    assert!(!off.is_on);
    assert_eq!(off.folder, Some(folder.display().to_string()));
    office.open_at(at(15, 9)).await;
    assert_eq!(names(&folder).len(), 1);
}

#[tokio::test]
async fn dbb_031_turned_on_again() {
    let office = office().await;
    let folder = office.folder("Sauvegardes");
    let backup = &office.backup;
    backup
        .choose_folder(folder.clone(), at(14, 9))
        .await
        .expect("kept");
    for (is_on, day, made) in [(false, 14, 1), (true, 14, 1), (false, 15, 1), (true, 15, 2)] {
        backup.set_on(is_on, at(day, 12)).await.expect("kept");
        assert_eq!(names(&folder).len(), made, "{is_on} on the {day}");
    }
}

#[tokio::test]
async fn dbb_020_the_opening_makes_the_backup_before_the_state_is_read() {
    let office = office().await;
    let folder = office.folder("Sauvegardes");
    let chosen = office.backup.choose_folder(folder.clone(), at(14, 9)).await;
    chosen.expect("kept");

    let reopened = opened_in(&office.app_folder).await;
    reopened.clone().start(|| at(15, 9)).await;

    assert_eq!(reopened.state().await.last_made_at, Some(at(15, 9)));
    assert_eq!(names(&folder).len(), 2);
}

/// A patient added to the database of this folder, the application closed.
async fn add_patient(app_folder: &TempDir, name: &str) {
    let db = Database::new(app_folder.path().to_path_buf(), false).await;
    let db = db.expect("the database");
    let insert = "INSERT INTO patient (id, is_anonymous, name) VALUES (?1, 0, ?1)";
    let added = sqlx::query(insert).bind(name).execute(db.get_pool()).await;
    added.expect("a patient");
}

async fn patients(app_folder: &TempDir) -> Vec<String> {
    let db = Database::new(app_folder.path().to_path_buf(), false).await;
    let db = db.expect("the database");
    let names = sqlx::query_scalar("SELECT name FROM patient ORDER BY name");
    names.fetch_all(db.get_pool()).await.expect("the patients")
}

/// Restores this backup on the computer of this folder, the application then closed.
async fn restore(app_folder: &TempDir, backup: &Path) {
    let automatic = opened_in(app_folder).await;
    let db = Database::new(app_folder.path().to_path_buf(), false).await;
    let restore = DbBackupOrchestrator::new(Arc::new(db.expect("the database")), automatic);
    restore.keep_restore_file(backup).await.expect("picked");
    restore.import_database().await.expect("staged");
}

#[tokio::test]
async fn dbb_s6_the_computer_breaks_down() {
    let office = office().await;
    let folder = office.folder("Disque");
    add_patient(&office.app_folder, "Before the backup").await;
    let chosen = office.backup.choose_folder(folder.clone(), at(14, 9)).await;
    chosen.expect("kept");
    add_patient(&office.app_folder, "Later that day").await;

    let new_computer = tempfile::tempdir().expect("another computer");
    let backup = folder.join("PatientManager_auto_20261214_090200.db.gz");
    restore(&new_computer, &backup).await;

    assert_eq!(patients(&new_computer).await, ["Before the backup"]);
    let state = opened_in(&new_computer).await.state().await;
    assert_eq!((state.is_on, state.folder), (false, None));
}

#[tokio::test]
async fn dbb_028_a_restore_changes_nothing_of_the_automatic_backup() {
    let office = office().await;
    let folder = office.folder("Sauvegardes");
    let first = office.backup.choose_folder(folder.clone(), at(14, 9)).await;
    first.expect("kept");
    office.backup.retry(at(15, 9)).await;
    let before = office.backup.state().await;

    let backup = folder.join("PatientManager_auto_20261214_090200.db.gz");
    restore(&office.app_folder, &backup).await;

    assert_eq!(opened_in(&office.app_folder).await.state().await, before);
}

#[tokio::test]
async fn dbb_020_a_day_that_begins_with_the_application_open() {
    let office = office().await;
    let folder = office.folder("Sauvegardes");
    let chosen = office.backup.choose_folder(folder.clone(), at(14, 9)).await;
    chosen.expect("kept");

    let day = office.backup.follow_day(at(14, 9).date(), at(14, 23)).await;
    assert_eq!(names(&folder).len(), 1);
    let day = office.backup.follow_day(day, at(15, 0)).await;

    assert_eq!(day, at(15, 0).date());
    assert_eq!(names(&folder).len(), 2);
}

#[tokio::test]
async fn dbb_023_a_file_that_cannot_be_removed_is_tried_again() {
    let mut office = office().await;
    let folder = office.folder("Sauvegardes");
    let chosen = office.backup.choose_folder(folder.clone(), at(1, 9)).await;
    chosen.expect("kept");
    for day in 2..=10 {
        office.open_at(at(day, 9)).await;
    }
    // A folder in its place is refused as a file held by another program is.
    let oldest = folder.join("PatientManager_auto_20261201_090200.db.gz");
    fs::remove_file(&oldest).expect("the file");
    fs::create_dir(&oldest).expect("the folder");

    let state = office.open_at(at(11, 9)).await;
    assert_eq!((state.failure, names(&folder).len()), (None, 11));
    fs::remove_dir(&oldest).expect("the folder");
    fs::write(&oldest, "free again").expect("the file");
    office.open_at(at(12, 9)).await;

    assert_eq!(names(&folder).len(), 10);
}

#[tokio::test]
async fn dbb_023_an_export_over_an_automatic_backup_is_never_removed() {
    let mut office = office().await;
    let folder = office.folder("Sauvegardes");
    let chosen = office.backup.choose_folder(folder.clone(), at(1, 9)).await;
    chosen.expect("kept");
    let first = folder.join("PatientManager_auto_20261201_090200.db.gz");
    office.export_over(&first).await;

    for day in 2..=12 {
        office.open_at(at(day, 9)).await;
    }

    assert!(first.exists());
    assert_eq!(names(&folder).len(), 11);
}

#[tokio::test]
async fn dbb_023_an_export_is_never_removed_though_the_record_could_not_be_written() {
    let office = office().await;
    let folder = office.folder("Sauvegardes");
    let chosen = office.backup.choose_folder(folder.clone(), at(1, 9)).await;
    chosen.expect("kept");
    let first = folder.join("PatientManager_auto_20261201_090200.db.gz");
    let record = office.app_folder.path().join(RECORD);
    fs::remove_file(&record).expect("the record");
    fs::create_dir(&record).expect("something in its place");
    fs::write(record.join("held"), "").expect("not empty");
    office.export_over(&first).await;
    fs::remove_dir_all(&record).expect("free again");

    for day in 2..=12 {
        office.backup.retry(at(day, 9)).await;
    }

    assert!(first.exists());
    assert_eq!(names(&folder).len(), 11);
}

#[tokio::test]
async fn dbb_024_the_files_of_a_folder_chosen_again_count_in_the_ten() {
    let mut office = office().await;
    let (synced, key) = (office.folder("Synchro"), office.folder("Cle"));
    let first = office.backup.choose_folder(synced.clone(), at(1, 9)).await;
    first.expect("kept");
    for day in 2..=10 {
        office.open_at(at(day, 9)).await;
    }
    let other = office.backup.choose_folder(key, at(11, 9)).await;
    other.expect("kept");

    let back = office
        .backup
        .choose_folder(synced.clone(), at(11, 10))
        .await;

    back.expect("kept");
    let names = names(&synced);
    assert_eq!(names.len(), 10);
    assert_eq!(names[0], "PatientManager_auto_20261202_090200.db.gz");
}

#[tokio::test]
async fn an_unreadable_record_leaves_the_backup_off() {
    let office = office().await;
    let path = office.app_folder.path().join(RECORD);
    fs::write(&path, "{").expect("a cut record");
    let state = opened_in(&office.app_folder).await.state().await;
    assert_eq!((state.is_on, state.folder), (false, None));
}

#[tokio::test]
async fn a_setting_that_cannot_be_written_is_refused_and_changes_nothing() {
    let office = office().await;
    let path = office.app_folder.path().join(RECORD);
    fs::create_dir(&path).expect("something in its place");
    fs::write(path.join("held"), "").expect("not empty");

    let refused = office
        .backup
        .choose_folder(office.folder("A"), at(14, 9))
        .await;

    assert!(matches!(refused, Err(DbBackupError::SettingNotSaved)));
    assert_eq!(office.backup.state().await.folder, None);
}

#[tokio::test]
async fn the_next_dialog_opens_where_the_last_one_closed() {
    let office = office().await;
    let folder = office.folder("Exports");
    office
        .backup
        .remember_picked(&folder.join("mine.db.gz"))
        .await;
    assert_eq!(office.backup.last_picked_folder().await, Some(folder));
}
