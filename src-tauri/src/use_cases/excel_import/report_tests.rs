use super::*;
use crate::use_cases::excel_import::dto::RefusedSheetReason;
use crate::use_cases::excel_import::excel_codec::SkipReason;

fn row(sheet: &str, row_number: u32) -> SkippedRow {
    SkippedRow {
        sheet: sheet.to_string(),
        row_number,
        patient_name: None,
        reason: SkipReason::MissingDate,
    }
}

#[test]
fn exi_220_skipped_lines_are_merged_by_month_then_row() {
    let merged = merge_skipped_rows(
        vec![
            row("Secu", 4),
            row("Fév", 9),
            row("Patiente", 7),
            row("Avr", 3),
        ],
        vec![row("Avr", 2), row("Fév", 10), row("Août", 5)],
    );
    let order: Vec<(&str, u32)> = merged
        .iter()
        .map(|row| (row.sheet.as_str(), row.row_number))
        .collect();
    assert_eq!(
        order,
        vec![
            ("Fév", 9),
            ("Fév", 10),
            ("Avr", 2),
            ("Avr", 3),
            ("Août", 5),
            ("Patiente", 7),
            ("Secu", 4),
        ]
    );
}

fn column_not_read(sheet: &str) -> SkippedRow {
    SkippedRow {
        reason: SkipReason::ColumnNotRead {
            title: "Versé".to_string(),
        },
        ..row(sheet, 1)
    }
}

fn names(sheets: &[&str]) -> Vec<String> {
    sheets.iter().map(|sheet| sheet.to_string()).collect()
}

/// EXI-212 — a refused month counts once, and so does each of its lines; a column is no line.
#[test]
fn exi_212_months_lines_and_columns_are_counted_apart() {
    let refused = [RefusedSheet {
        sheet: "Jan".to_string(),
        reason: RefusedSheetReason::NoAcceptedRow,
    }];
    let skipped = [
        row("Jan", 4),
        row("Jan", 5),
        column_not_read("Fév"),
        row("Fév", 9),
        row("Secu", 2),
    ];
    assert_eq!(
        left_out(&refused, &skipped, &names(&["Fév"]), &names(&["Fév"])),
        LeftOut {
            months: 1,
            lines: 4,
            columns: 1
        }
    );
}

/// EXI-212 — the lines and the columns of a month the user did not choose are not counted.
#[test]
fn exi_s38_a_month_that_was_not_chosen_is_not_left_out() {
    let skipped = [row("Jan", 4), column_not_read("Jan")];
    assert_eq!(
        left_out(&[], &skipped, &names(&["Jan", "Mars"]), &names(&["Mars"])),
        LeftOut::default()
    );
}

#[test]
fn exi_213_an_import_is_partial_unless_it_did_nothing_for_the_months() {
    let lines = LeftOut {
        lines: 1,
        ..LeftOut::default()
    };
    let columns = LeftOut {
        columns: 1,
        ..LeftOut::default()
    };
    let months = LeftOut {
        months: 1,
        ..LeftOut::default()
    };
    assert_eq!(outcome(LeftOut::default(), 1), ImportOutcome::Complete);
    assert_eq!(outcome(LeftOut::default(), 0), ImportOutcome::Complete);
    assert_eq!(outcome(lines, 1), ImportOutcome::Partial);
    assert_eq!(outcome(columns, 1), ImportOutcome::Partial);
    assert_eq!(outcome(months, 1), ImportOutcome::Partial);
    // A workbook with no month: its patients and its funds were imported.
    assert_eq!(outcome(lines, 0), ImportOutcome::Partial);
    assert_eq!(outcome(months, 0), ImportOutcome::NoMonthImported);
}
