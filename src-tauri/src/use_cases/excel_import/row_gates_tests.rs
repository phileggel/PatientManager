use super::*;

fn dated(date: &str) -> ExcelProcedure {
    ExcelProcedure {
        patient_name: "Claire Exemple".to_string(),
        patient_temp_id: "tmp-1".to_string(),
        fund_temp_id: None,
        procedure_type_tmp_id: "type-1".to_string(),
        amount: 10000,
        procedure_date: date.to_string(),
        sheet_month: "Jan".to_string(),
        payment_method: None,
        confirmed_payment_date: None,
        paid_amount: None,
        awaited_amount: None,
        source_row: 2,
    }
}

#[test]
fn exi_282_the_year_is_the_one_most_rows_are_dated_in() {
    let rows = [
        dated("2025-01-12"),
        dated("2026-01-12"),
        dated("2026-02-12"),
        dated("not-a-date"),
    ];
    assert_eq!(workbook_year(&rows), Some(2026));
}

#[test]
fn exi_282_a_tie_takes_the_latest_year() {
    let rows = [dated("2026-01-12"), dated("2025-01-12")];
    assert_eq!(workbook_year(&rows), Some(2026));
}

#[test]
fn exi_171_no_well_formed_date_gives_no_year() {
    let rows = [dated("not-a-date"), dated("")];
    assert_eq!(workbook_year(&rows), None);
}
