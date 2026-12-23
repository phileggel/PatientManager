//! The skipped lines of an import's report (EXI-220).

use crate::use_cases::excel_import::excel_codec::{sheet_nominal_month, SkippedRow};

/// EXI-220 — the lines the parse skipped and those the import did, in one list: by sheet
/// in month order, then by row. The sheets of no month (`Patiente`, `Secu`) come last.
pub(super) fn merge_skipped_rows(
    parse: Vec<SkippedRow>,
    import: Vec<SkippedRow>,
) -> Vec<SkippedRow> {
    let mut rows = parse;
    rows.extend(import);
    rows.sort_by_cached_key(|row| {
        let month = sheet_nominal_month(&row.sheet);
        (month.is_none(), month, row.sheet.clone(), row.row_number)
    });
    rows
}

#[cfg(test)]
#[path = "report_tests.rs"]
mod tests;
