//! The temporary file an export writes in the folder the user chose. A note beside the
//! database names it while it is written, so that the next start removes what an export
//! the application did not survive left there (DBB-012 to DBB-014).

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use super::db::DATABASE_FILENAME;
use super::logger::BACKEND;
use super::secure_path;

/// What the name of a note ends with.
const NOTE_SUFFIX: &str = ".export_note";

/// The note of one running export.
pub(super) struct ExportNote {
    path: PathBuf,
    temp: PathBuf,
}

impl ExportNote {
    /// Notes `temp` in `folder`, on the disk before the export writes a byte.
    pub(super) fn write(folder: &Path, temp: &Path) -> io::Result<Self> {
        let text = temp
            .to_str()
            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        let id = uuid::Uuid::new_v4().simple();
        let path = folder.join(format!("{DATABASE_FILENAME}.{id}{NOTE_SUFFIX}"));
        let mut file = fs::File::create_new(&path)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        Ok(Self {
            path,
            temp: temp.to_path_buf(),
        })
    }

    /// Drops the note once the temporary file is gone; keeps it for the next start otherwise.
    pub(super) fn settle(self) {
        if !is_removed(&self.temp) {
            return;
        }
        if let Err(e) = fs::remove_file(&self.path) {
            tracing::warn!(target: BACKEND, error = %e, "Cannot remove the note of an export");
        }
    }
}

/// Removes the temporary files the notes in `folder` name, and those notes. One that cannot
/// be removed keeps its note, for the next start.
pub(super) fn remove_leftovers(folder: &Path) {
    // `db` says why a folder cannot be read, as it looks there for its own files.
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    for entry in entries {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !(name.starts_with(DATABASE_FILENAME) && name.ends_with(NOTE_SUFFIX)) {
            continue;
        }
        let path = entry.path();
        match fs::read(&path) {
            Ok(text) => {
                let temp = PathBuf::from(String::from_utf8_lossy(&text).into_owned());
                ExportNote { path, temp }.settle();
            }
            Err(e) => {
                tracing::warn!(target: BACKEND, error = %e, "Cannot read the note of an export");
            }
        }
    }
}

/// Whether nothing is left to remove at `temp`, once tried. A folder that is missing or
/// cannot be read may come back with the file in it, so it answers no.
fn is_removed(temp: &Path) -> bool {
    // A note cut short names no file an export wrote: never remove another one.
    if !secure_path::is_temp_file(temp) {
        return true;
    }
    match fs::remove_file(temp) {
        Ok(()) => true,
        Err(e) if e.kind() == io::ErrorKind::NotFound => temp
            .parent()
            .is_some_and(|folder| fs::read_dir(folder).is_ok()),
        Err(e) => {
            tracing::warn!(target: BACKEND, error = %e, "Cannot remove an unfinished export");
            false
        }
    }
}

#[cfg(test)]
#[path = "export_leftover_tests.rs"]
mod tests;
