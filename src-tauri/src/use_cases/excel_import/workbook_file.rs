//! Opening the picked workbook, within its size limits (EXI-011, EXI-012, EXI-013), its
//! sheets readable (EXI-014).

use std::fs::File;
use std::io::Read;
use std::path::Path;

use calamine::{DataRef, Reader, Xlsx, XlsxError};
use zip::ZipArchive;

use crate::shared::logger::BACKEND;
use crate::use_cases::excel_import::error::ExcelImportError;
use crate::use_cases::excel_import::excel_codec as codec;

/// The largest workbook read: a picked file above it is refused before it is opened.
const MAX_FILE_BYTES: u64 = 50 * 1024 * 1024;

/// The most a workbook may decompress to: far above any practice's. It bounds the bytes
/// read, not what the cells take in memory.
const MAX_CONTENT_BYTES: u64 = 1024 * 1024 * 1024;

/// EXI-012 — the most cells a sheet may span: calamine gives each one memory, blank or not.
const MAX_SHEET_CELLS: u64 = 20_000_000;

/// EXI-013 — the most text the sheets may show: calamine copies it into each cell showing it.
const MAX_TEXT_BYTES: u64 = 100 * 1024 * 1024;

/// Opens the workbook at `path`, refused past any of its limits or for a sheet that cannot
/// be read.
pub(super) fn open(path: &Path) -> Result<Xlsx<File>, ExcelImportError> {
    let mut workbook = open_within(path, MAX_FILE_BYTES, MAX_CONTENT_BYTES)?;
    ensure_sheets_within(&mut workbook, MAX_SHEET_CELLS, MAX_TEXT_BYTES)?;
    Ok(workbook)
}

/// Reads the cells of every sheet the import reads one by one, before calamine builds a
/// range from them. The first sheet unreadable or too large is named, in the workbook's
/// order; one that is both is unreadable, as it is read to its end first (EXI-014A).
fn ensure_sheets_within(
    workbook: &mut Xlsx<File>,
    cells_cap: u64,
    text_cap: u64,
) -> Result<(), ExcelImportError> {
    let mut text = 0;
    for sheet in workbook.sheet_names() {
        if !is_read(&sheet) {
            continue;
        }
        let mut cells = workbook
            .worksheet_cells_reader(&sheet)
            .map_err(|e| unreadable(&sheet, &e))?;
        let mut extent: Option<Extent> = None;
        while let Some(cell) = cells.next_cell().map_err(|e| unreadable(&sheet, &e))? {
            if *cell.get_value() == DataRef::Empty {
                continue;
            }
            extent = Some(Extent::with(extent, cell.get_position()));
            text += text_bytes(cell.get_value());
        }
        if let Some(extent) = extent.filter(|extent| extent.cells() > cells_cap) {
            let last_cell = cell_name(extent.last);
            tracing::error!(target: BACKEND, sheet, last_cell, cells_cap, "Sheet above its size cap");
            return Err(ExcelImportError::SheetTooLarge { sheet, last_cell });
        }
    }
    if text > text_cap {
        tracing::error!(target: BACKEND, text_cap, "Excel file's text above its size cap");
        return Err(ExcelImportError::InvalidFormat);
    }
    Ok(())
}

fn unreadable(sheet: &str, cause: &XlsxError) -> ExcelImportError {
    tracing::error!(target: BACKEND, sheet, cause = kind(cause), "Sheet unreadable");
    ExcelImportError::SheetUnreadable {
        sheet: sheet.to_string(),
    }
}

/// The name of the error alone: what it holds may be a cell's text, a patient's name (B44).
fn kind(cause: &XlsxError) -> String {
    format!("{cause:?}")
        .chars()
        .take_while(|c| c.is_alphanumeric())
        .collect()
}

/// EXI-010 — whether the import reads the sheet of this name.
fn is_read(sheet: &str) -> bool {
    sheet == codec::PATIENTE_SHEET
        || sheet == codec::SECU_SHEET
        || codec::MONTHLY_SHEET_VARIATIONS
            .iter()
            .any(|(_, variations)| variations.contains(&sheet))
}

/// The smallest rectangle that holds every filled cell: its corners, `(row, column)` from 0.
struct Extent {
    first: (u32, u32),
    last: (u32, u32),
}

impl Extent {
    fn with(extent: Option<Self>, (row, col): (u32, u32)) -> Self {
        let Self { first, last } = extent.unwrap_or(Self {
            first: (row, col),
            last: (row, col),
        });
        Self {
            first: (first.0.min(row), first.1.min(col)),
            last: (last.0.max(row), last.1.max(col)),
        }
    }

    fn cells(&self) -> u64 {
        let side = |first: u32, last: u32| u64::from(last - first) + 1;
        side(self.first.0, self.last.0).saturating_mul(side(self.first.1, self.last.1))
    }
}

fn text_bytes(value: &DataRef) -> u64 {
    match value {
        DataRef::String(text) | DataRef::DateTimeIso(text) | DataRef::DurationIso(text) => {
            text.len() as u64
        }
        DataRef::SharedString(text) => text.len() as u64,
        _ => 0,
    }
}

/// A cell's name as Excel shows it: `(0, 27)` is `AB1`.
fn cell_name((row, col): (u32, u32)) -> String {
    let mut letters = Vec::new();
    let mut left = u64::from(col) + 1;
    while left > 0 {
        left -= 1;
        letters.push(char::from(b'A' + (left % 26) as u8));
        left /= 26;
    }
    let column: String = letters.iter().rev().collect();
    format!("{column}{}", u64::from(row) + 1)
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
        tracing::error!(target: BACKEND, cause = kind(&e), "Failed to read file as xlsx workbook");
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
