//! What the automatic backup is due, keeps and becomes (DBB-020 to DBB-031).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use chrono::{NaiveDate, NaiveDateTime};

use crate::shared::automatic_backup_record::{
    AutomaticBackupFailure, AutomaticBackupFile, AutomaticBackupRecord,
};
use crate::shared::db_backup::ExportFailure;
use crate::shared::logger::BACKEND;

/// DBB-023 — how many automatic backups stay in the folder.
const KEPT: usize = 10;

impl AutomaticBackupRecord {
    /// DBB-024 — the folder the user chose: the backup is on.
    pub(super) fn with_folder(self, folder: PathBuf) -> Self {
        Self {
            is_on: true,
            last_picked_folder: Some(folder.clone()),
            folder: Some(folder),
            failure: None,
            ..self
        }
    }

    /// DBB-029, DBB-031 — off, or on again; with no folder, it stays off (DBB-021).
    pub(super) fn turned(self, is_on: bool) -> Self {
        Self {
            is_on: is_on && self.folder.is_some(),
            ..self
        }
    }

    /// The folder where a dialog was closed: the next one opens there.
    pub(super) fn with_last_picked(self, file: &Path) -> Self {
        Self {
            last_picked_folder: file.parent().map(Path::to_path_buf),
            ..self
        }
    }

    /// DBB-025 — an attempt failed: nothing else changes.
    pub(super) fn failed(self, reason: ExportFailure, at: NaiveDateTime) -> Self {
        Self {
            failure: Some(AutomaticBackupFailure { reason, at }),
            ..self
        }
    }

    /// A backup was made; the files still looked after are these.
    pub(super) fn succeeded(self, files: Vec<AutomaticBackupFile>) -> Self {
        Self {
            files,
            failure: None,
            ..self
        }
    }

    /// DBB-023 — the user exported over this file: it is theirs now, and never removed.
    pub(super) fn without_file(mut self, exported: &Path) -> Self {
        self.files.retain(|file| {
            file.path.file_name() != exported.file_name()
                || fs::canonicalize(&file.path).ok().as_deref() != Some(exported)
        });
        self
    }

    /// The files made in the folder chosen now, oldest first.
    pub(super) fn files_in_folder(&self) -> impl DoubleEndedIterator<Item = &AutomaticBackupFile> {
        let folder = self.folder.as_deref();
        self.files
            .iter()
            .filter(move |file| folder.is_some() && file.path.parent() == folder)
    }

    /// DBB-020, DBB-027 — whether the folder is still without the day's backup.
    pub(super) fn is_due(&self, today: NaiveDate) -> bool {
        let is_made = self
            .files_in_folder()
            .any(|file| file.made_at.date() == today);
        self.is_on && self.folder.is_some() && (self.failure.is_some() || !is_made)
    }
}

/// DBB-023 — removes the oldest of these files of `folder` beyond the ten kept, and gives those
/// left. One already gone is forgotten and counts for nothing; one that cannot be removed is
/// tried again next time.
pub(super) fn remove_oldest(
    files: Vec<AutomaticBackupFile>,
    folder: &Path,
) -> Vec<AutomaticBackupFile> {
    let (mut here, mut left): (Vec<_>, Vec<_>) = files
        .into_iter()
        .partition(|file| file.path.parent() == Some(folder));
    here.retain(|file| !is_gone(&file.path));
    let mut beyond = here.len().saturating_sub(KEPT);
    here.retain(|file| {
        let is_beyond = beyond > 0;
        beyond = beyond.saturating_sub(1);
        !(is_beyond && is_removed(&file.path))
    });
    left.append(&mut here);
    left
}

fn is_gone(path: &Path) -> bool {
    matches!(fs::symlink_metadata(path), Err(e) if e.kind() == io::ErrorKind::NotFound)
}

fn is_removed(path: &Path) -> bool {
    fs::remove_file(path)
        .inspect_err(|e| {
            tracing::warn!(target: BACKEND, error = %e, "Cannot remove an old automatic backup");
        })
        .is_ok()
}
