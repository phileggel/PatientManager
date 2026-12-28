//! What this computer remembers of the automatic backup: a file beside the database, never in
//! it, so that a restore does not change it and another computer does not have it (DBB-028).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use chrono::NaiveDateTime;
use serde::{Deserialize, Serialize};
use specta::Type;

use super::db_backup::ExportFailure;
use super::logger::BACKEND;
use super::secure_path;

/// What the name of the file adds to the database's.
const RECORD_SUFFIX: &str = ".automatic_backup.json";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct AutomaticBackupRecord {
    pub(crate) is_on: bool,
    pub(crate) folder: Option<PathBuf>,
    /// The files the application made by itself and still has to look after, oldest first.
    pub(crate) files: Vec<AutomaticBackupFile>,
    /// Why the last attempt failed; none once one succeeded.
    pub(crate) failure: Option<AutomaticBackupFailure>,
    /// Where the last dialog of this window was closed: the next one opens there.
    pub(crate) last_picked_folder: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct AutomaticBackupFile {
    pub(crate) path: PathBuf,
    pub(crate) made_at: NaiveDateTime,
}

/// DBB-025 — an attempt that failed, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct AutomaticBackupFailure {
    pub reason: ExportFailure,
    #[specta(type = String)]
    pub at: NaiveDateTime,
}

impl AutomaticBackupRecord {
    /// Where the record of the database at `db_path` is.
    pub(crate) fn path_beside(db_path: &Path) -> PathBuf {
        let name = db_path.file_name().unwrap_or_default().to_string_lossy();
        db_path.with_file_name(format!("{name}{RECORD_SUFFIX}"))
    }

    /// The record at `path`; a new one when there is none, or none that can be read: the
    /// automatic backup is then off, and the user is told that no folder is chosen.
    pub(crate) fn read(path: &Path) -> Self {
        let text = match fs::read(path) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Self::default(),
            Err(e) => {
                tracing::error!(target: BACKEND, error = %e, "Cannot read the automatic backup's record");
                return Self::default();
            }
        };
        serde_json::from_slice(&text).unwrap_or_else(|e| {
            tracing::error!(target: BACKEND, line = e.line(), "The automatic backup's record is unreadable");
            Self::default()
        })
    }

    pub(crate) fn save(&self, path: &Path) -> io::Result<()> {
        let text = serde_json::to_vec_pretty(self)?;
        secure_path::write_replacing(path, |file| io::Write::write_all(file, &text))
    }
}
