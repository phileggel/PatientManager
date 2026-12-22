//! Opening the picked workbook, within its size limits (EXI-011).

use std::fs::File;
use std::io::Read;
use std::path::Path;

use calamine::{Reader, Xlsx};
use zip::ZipArchive;

use crate::shared::logger::BACKEND;
use crate::use_cases::excel_import::error::ExcelImportError;

/// The largest workbook read: a picked file above it is refused before it is opened.
const MAX_FILE_BYTES: u64 = 50 * 1024 * 1024;

/// The most a workbook may decompress to: far above any practice's. It bounds the bytes
/// read, not what the cells take in memory.
const MAX_CONTENT_BYTES: u64 = 1024 * 1024 * 1024;

/// Opens the workbook at `path`, refused as unreadable past either limit.
pub(super) fn open(path: &Path) -> Result<Xlsx<File>, ExcelImportError> {
    open_within(path, MAX_FILE_BYTES, MAX_CONTENT_BYTES)
}

fn open_within(
    path: &Path,
    file_cap: u64,
    content_cap: u64,
) -> Result<Xlsx<File>, ExcelImportError> {
    let file = File::open(path).map_err(|e| {
        tracing::error!(target: BACKEND, err = ?e, "Failed to open Excel file");
        ExcelImportError::InvalidFormat
    })?;
    ensure_file_under(&file, file_cap)?;
    ensure_content_under(&file, content_cap)?;
    Xlsx::new(file).map_err(|e| {
        tracing::error!(target: BACKEND, err = ?e, "Failed to read file as xlsx workbook");
        ExcelImportError::InvalidFormat
    })
}

fn ensure_file_under(file: &File, cap: u64) -> Result<(), ExcelImportError> {
    let size = file.metadata().map_err(|e| {
        tracing::error!(target: BACKEND, err = ?e, "Failed to read the Excel file's size");
        ExcelImportError::InvalidFormat
    })?;
    if size.len() > cap {
        tracing::error!(target: BACKEND, cap, "Excel file above its size cap");
        return Err(ExcelImportError::InvalidFormat);
    }
    Ok(())
}

/// Counts the bytes the archive's entries give when read, together. An entry that cannot be
/// read counts for what it gave: calamine, which reads through the same crate, gets no more.
fn ensure_content_under(file: &File, cap: u64) -> Result<(), ExcelImportError> {
    let mut archive = ZipArchive::new(file).map_err(|e| {
        tracing::error!(target: BACKEND, err = ?e, "Failed to read file as an archive");
        ExcelImportError::InvalidFormat
    })?;
    let mut left = cap;
    let mut buffer = [0; 64 * 1024];
    for index in 0..archive.len() {
        let Ok(mut entry) = archive.by_index(index) else {
            continue;
        };
        while let Ok(read @ 1..) = entry.read(&mut buffer) {
            let read = read as u64;
            if read > left {
                tracing::error!(target: BACKEND, cap, "Excel file decompresses past its size cap");
                return Err(ExcelImportError::InvalidFormat);
            }
            left -= read;
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "workbook_file_tests.rs"]
mod tests;
