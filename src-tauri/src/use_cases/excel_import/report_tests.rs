use super::*;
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
