//! The automatic backup: one a day the application is used, in the folder the user chose, the
//! ten last kept (DBB-020 to DBB-031).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use chrono::{NaiveDate, NaiveDateTime};
use serde::Serialize;
use specta::Type;
use tokio::sync::Mutex;

use crate::shared::automatic_backup_record::{
    AutomaticBackupFailure, AutomaticBackupFile, AutomaticBackupRecord,
};
use crate::shared::db_backup;
use crate::shared::event_bus::{AutomaticBackupUpdated, EventBus};
use crate::shared::logger::BACKEND;
use crate::shared::secure_path;
use crate::shared::Database;

use super::automatic_rules::remove_oldest;
use super::error::DbBackupError;

/// How often the day is looked at: the application may stay open from one to the next.
const DAY_CHECK: Duration = Duration::from_secs(60);

/// What the window shows of the automatic backup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct AutomaticBackupState {
    pub is_on: bool,
    /// None as long as none was ever chosen (DBB-030).
    pub folder: Option<String>,
    /// The last one made in that folder.
    #[specta(type = Option<String>)]
    pub last_made_at: Option<NaiveDateTime>,
    pub failure: Option<AutomaticBackupFailure>,
}

impl From<&AutomaticBackupRecord> for AutomaticBackupState {
    fn from(record: &AutomaticBackupRecord) -> Self {
        Self {
            is_on: record.is_on,
            folder: record.folder.as_ref().map(|f| f.display().to_string()),
            last_made_at: record.files_in_folder().next_back().map(|f| f.made_at),
            failure: record.failure.clone(),
        }
    }
}

/// Holds what the computer remembers of the automatic backup, and makes one at a time.
pub struct AutomaticBackupService {
    db: Arc<Database>,
    event_bus: Arc<EventBus>,
    record_path: PathBuf,
    /// Held from the start of a change to its end, a backup included: whoever reads the state
    /// learns how the attempt under way ends.
    turn: Arc<Mutex<()>>,
    /// Held only to read or write the record: a dialog opens while a backup is made. Under
    /// `turn`, only `last_picked_folder` can change.
    record: Mutex<AutomaticBackupRecord>,
}

impl AutomaticBackupService {
    pub fn new(db: Arc<Database>, event_bus: Arc<EventBus>) -> Self {
        let record_path = AutomaticBackupRecord::path_beside(db.get_path());
        let record = Mutex::new(AutomaticBackupRecord::read(&record_path));
        Self {
            db,
            event_bus,
            record_path,
            turn: Arc::default(),
            record,
        }
    }

    /// DBB-020, DBB-027 — makes the backup the opening asks for, then the one of each new day,
    /// without holding the start.
    pub async fn start(self: Arc<Self>, now: fn() -> NaiveDateTime) {
        let opening = self.turn.clone().lock_owned().await;
        tokio::spawn(async move {
            let opened = now();
            let mut day = opened.date();
            // The window reads the state once this ends: nothing else to tell it.
            self.back_up_if_due(opened).await;
            drop(opening);
            loop {
                tokio::time::sleep(DAY_CHECK).await;
                day = self.follow_day(day, now()).await;
            }
        });
    }

    /// DBB-020, DBB-026, DBB-027 — once a new day has begun, makes its backup and tells the
    /// window. Gives the day it is.
    pub async fn follow_day(&self, last: NaiveDate, now: NaiveDateTime) -> NaiveDate {
        if now.date() != last {
            self.retry(now).await;
            let _ = (self.event_bus).publish::<AutomaticBackupUpdated>(AutomaticBackupUpdated);
        }
        now.date()
    }

    pub async fn state(&self) -> AutomaticBackupState {
        let _turn = self.turn.lock().await;
        self.shown().await
    }

    /// DBB-024 — keeps the folder the user chose, turns the backup on, and makes one at once.
    /// The application's own folder is refused (DBB-015).
    pub async fn choose_folder(
        &self,
        folder: PathBuf,
        now: NaiveDateTime,
    ) -> Result<AutomaticBackupState, DbBackupError> {
        secure_path::refuse_app_folder(&folder)?;
        let _turn = self.turn.lock().await;
        self.change(|record| record.with_folder(folder)).await?;
        self.back_up(now).await;
        Ok(self.shown().await)
    }

    /// DBB-029, DBB-031 — turns the backup off, or on again with the folder remembered.
    pub async fn set_on(
        &self,
        is_on: bool,
        now: NaiveDateTime,
    ) -> Result<AutomaticBackupState, DbBackupError> {
        let _turn = self.turn.lock().await;
        self.change(|record| record.turned(is_on)).await?;
        self.back_up_if_due(now).await;
        Ok(self.shown().await)
    }

    /// DBB-027 — tries a failed backup again.
    pub async fn retry(&self, now: NaiveDateTime) -> AutomaticBackupState {
        let _turn = self.turn.lock().await;
        self.back_up_if_due(now).await;
        self.shown().await
    }

    pub async fn last_picked_folder(&self) -> Option<PathBuf> {
        self.record.lock().await.last_picked_folder.clone()
    }

    /// Where the next dialog opens. A convenience: not keeping it refuses nothing.
    pub async fn remember_picked(&self, file: &Path) {
        let _ = self.change(|record| record.with_last_picked(file)).await;
    }

    /// DBB-023 — what the user exports over an automatic backup is no longer one.
    pub async fn forget_file(&self, exported: &Path) {
        let known = self.record.lock().await.clone();
        // Any other export does not wait for a backup under way.
        if known.clone().without_file(exported) == known {
            return;
        }
        let _turn = self.turn.lock().await;
        self.change_regardless(|record| record.without_file(exported))
            .await;
    }

    async fn shown(&self) -> AutomaticBackupState {
        AutomaticBackupState::from(&*self.record.lock().await)
    }

    async fn back_up_if_due(&self, now: NaiveDateTime) {
        let is_due = self.record.lock().await.is_due(now.date());
        if is_due {
            self.back_up(now).await;
        }
    }

    /// DBB-022, DBB-023, DBB-025 — one backup in the folder, then the oldest go. A failure
    /// removes nothing.
    async fn back_up(&self, now: NaiveDateTime) {
        let (folder, mut files) = {
            let record = self.record.lock().await;
            let Some(folder) = record.folder.clone() else {
                return;
            };
            (folder, record.files.clone())
        };
        let name = format!("PatientManager_auto_{}.db.gz", now.format("%Y%m%d_%H%M%S"));
        let path = folder.join(name);
        let outcome = match db_backup::export(&self.db, &path).await {
            Ok(()) => {
                // Made twice in one second, a file is still one.
                files.retain(|file| file.path != path);
                files.push(AutomaticBackupFile { path, made_at: now });
                let made = files.clone();
                let left = tokio::task::spawn_blocking(move || remove_oldest(files, &folder));
                Ok(left.await.unwrap_or(made))
            }
            Err(reason) => {
                tracing::warn!(target: BACKEND, ?reason, "The automatic backup failed");
                Err(reason)
            }
        };
        let after = |record: AutomaticBackupRecord| match &outcome {
            Ok(files) => record.succeeded(files.clone()),
            Err(reason) => record.failed(*reason, now),
        };
        self.change_regardless(after).await;
    }

    /// For what has happened already: not written on the disk, it still holds until the
    /// application closes, and the next change writes it.
    async fn change_regardless(
        &self,
        change: impl Fn(AutomaticBackupRecord) -> AutomaticBackupRecord,
    ) {
        if self.change(&change).await.is_err() {
            let mut record = self.record.lock().await;
            *record = change(record.clone());
        }
    }

    /// Changes the record once it is on the disk; not written, nothing changes.
    async fn change(
        &self,
        change: impl FnOnce(AutomaticBackupRecord) -> AutomaticBackupRecord,
    ) -> Result<(), DbBackupError> {
        let mut record = self.record.lock().await;
        let next = change(record.clone());
        let (saved, path) = (next.clone(), self.record_path.clone());
        let written = tokio::task::spawn_blocking(move || saved.save(&path)).await;
        if let Err(error) = written
            .map_err(std::io::Error::other)
            .and_then(|saved| saved)
        {
            tracing::error!(target: BACKEND, %error, "Cannot keep the automatic backup's record");
            return Err(DbBackupError::SettingNotSaved);
        }
        *record = next;
        Ok(())
    }
}
