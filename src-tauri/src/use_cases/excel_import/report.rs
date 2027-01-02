//! The skipped lines of an import's report (EXI-220), and what they make of its result.

use crate::use_cases::excel_import::dto::{ImportOutcome, LeftOut, RefusedSheet};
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

/// EXI-212 — the months refused, the lines reported and the columns not read. Those of a
/// sheet the user could choose and did not are left out by the user, not by the import.
pub(super) fn left_out(
    refused_sheets: &[RefusedSheet],
    skipped_rows: &[SkippedRow],
    selectable_sheets: &[String],
    selected_sheets: &[String],
) -> LeftOut {
    let mut left_out = LeftOut {
        months: refused_sheets.len() as u32,
        ..LeftOut::default()
    };
    for row in skipped_rows {
        if selectable_sheets.contains(&row.sheet) && !selected_sheets.contains(&row.sheet) {
            continue;
        }
        if row.reason.is_about_a_row() {
            left_out.lines += 1;
        } else {
            left_out.columns += 1;
        }
    }
    left_out
}

/// EXI-213 — nothing left out, something, or every month.
pub(super) fn outcome(left_out: LeftOut, months_imported: u32) -> ImportOutcome {
    if left_out == LeftOut::default() {
        ImportOutcome::Complete
    } else if left_out.months > 0 && months_imported == 0 {
        ImportOutcome::NoMonthImported
    } else {
        ImportOutcome::Partial
    }
}

#[cfg(test)]
#[path = "report_tests.rs"]
mod tests;
