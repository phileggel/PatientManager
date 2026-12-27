//! The rows of a sheet, numbered and with their columns counted as Excel shows them.
//! calamine starts a range at the first filled cell, which may be neither on row 1 nor in
//! column A.

use std::borrow::Cow;

use calamine::{Data, Range};

/// The most blank cells put back before a row: past column D, only the titles place a
/// column (EXI-010), and a sheet that starts far to the right would cost their memory.
const MAX_BLANKS_BEFORE: usize = 4;

/// The number in the sheet of the first row of a range.
pub(super) fn first_row(range: &Range<Data>) -> u32 {
    range.start().map_or(0, |(row, _)| row) + 1
}

/// Each row with its number in the sheet, its first cells those of columns A to D.
pub(super) fn numbered_rows(range: &Range<Data>) -> impl Iterator<Item = (u32, Cow<'_, [Data]>)> {
    let first_column = range.start().map_or(0, |(_, column)| column as usize);
    let blanks = vec![Data::Empty; first_column.min(MAX_BLANKS_BEFORE)];
    (first_row(range)..).zip(range.rows().map(move |row| {
        if blanks.is_empty() {
            Cow::Borrowed(row)
        } else {
            Cow::Owned([blanks.as_slice(), row].concat())
        }
    }))
}
