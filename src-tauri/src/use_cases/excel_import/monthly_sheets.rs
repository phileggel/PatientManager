//! The monthly sheets of a workbook: the one read for each month, or why none is
//! (EXI-010, EXI-015, EXI-016).

use std::fs::File;

use calamine::{Data, Range, Reader, Xlsx};

use crate::use_cases::excel_import::excel_codec::{RowSsn, UnreadSheet, UnreadSheetReason};
use crate::use_cases::excel_import::monthly_row::{row_ssn, ColIdx};

/// What the workbook holds for one month.
pub(super) enum MonthSheet {
    /// None of the month's names is listed.
    Missing,
    /// EXI-016 — a sheet with no filled cell: neither read nor reported.
    Empty,
    /// Its rows still say who a name can be (EXI-034).
    NotRead {
        sheet: UnreadSheet,
        row_ssns: Vec<RowSsn>,
    },
    Read(SheetRows),
}

/// A sheet and the columns its header row gives.
pub(super) struct SheetRows {
    range: Range<Data>,
    pub(super) columns: ColIdx,
    /// The place of the header row in `range`.
    header: usize,
}

impl SheetRows {
    /// The rows under the header, each with its number in the sheet.
    pub(super) fn rows(&self) -> impl Iterator<Item = (u32, &[Data])> {
        numbered_rows(&self.range).skip(self.header + 1)
    }

    pub(super) fn header_number(&self) -> u32 {
        first_row(&self.range) + self.header as u32
    }
}

/// The number of the first row of a range, which starts at the first filled one.
fn first_row(range: &Range<Data>) -> u32 {
    range.start().map_or(0, |(row, _)| row) + 1
}

fn numbered_rows(range: &Range<Data>) -> impl Iterator<Item = (u32, &[Data])> {
    (first_row(range)..).zip(range.rows())
}

/// The sheet of `month`, among those the workbook lists under one of its `names`.
pub(super) fn month_sheet(workbook: &mut Xlsx<File>, month: &str, names: &[&str]) -> MonthSheet {
    let listed: Vec<String> = workbook
        .sheet_names()
        .into_iter()
        .filter(|sheet| names.contains(&sheet.as_str()))
        .collect();
    match listed.as_slice() {
        [] => MonthSheet::Missing,
        [name] => {
            let Ok(range) = workbook.worksheet_range(name) else {
                return MonthSheet::Missing;
            };
            only_sheet(range, month, name)
        }
        _ => {
            // One range at a time: each may take a large part of the memory.
            let row_ssns = listed
                .iter()
                .filter_map(|name| workbook.worksheet_range(name).ok())
                .flat_map(|range| all_row_ssns(&range, month))
                .collect();
            not_read(
                month,
                UnreadSheetReason::SeveralSheets { names: listed },
                row_ssns,
            )
        }
    }
}

fn only_sheet(range: Range<Data>, month: &str, name: &str) -> MonthSheet {
    if range.rows().flatten().all(|cell| *cell == Data::Empty) {
        return MonthSheet::Empty;
    }
    let header = range
        .rows()
        .enumerate()
        .find_map(|(place, row)| Some((place, ColIdx::from_header_row(row)?)));
    match header {
        Some((header, columns)) => MonthSheet::Read(SheetRows {
            range,
            columns,
            header,
        }),
        None => not_read(
            month,
            UnreadSheetReason::NoHeaderRow {
                name: name.to_string(),
            },
            all_row_ssns(&range, month),
        ),
    }
}

fn not_read(month: &str, reason: UnreadSheetReason, row_ssns: Vec<RowSsn>) -> MonthSheet {
    MonthSheet::NotRead {
        sheet: UnreadSheet {
            month: month.to_string(),
            reason,
        },
        row_ssns,
    }
}

fn all_row_ssns(range: &Range<Data>, month: &str) -> Vec<RowSsn> {
    numbered_rows(range)
        .filter_map(|(number, row)| row_ssn(row, month, number))
        .collect()
}
