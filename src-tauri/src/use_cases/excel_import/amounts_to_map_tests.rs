use super::*;

/// A row of a monthly sheet; the tests of `dto.rs` use it too.
pub(in crate::use_cases::excel_import) fn procedure(
    tmp_id: &str,
    amount: i64,
    sheet: &str,
) -> ExcelProcedure {
    ExcelProcedure {
        patient_name: "Claire Exemple".to_string(),
        patient_temp_id: "tmp-patient".to_string(),
        fund_temp_id: None,
        procedure_type_tmp_id: tmp_id.to_string(),
        amount,
        procedure_date: "2026-05-15".to_string(),
        sheet_month: sheet.to_string(),
        payment_method: None,
        confirmed_payment_date: None,
        paid_amount: None,
        awaited_amount: None,
        source_row: 2,
    }
}

fn to_map(sheets: &[&str]) -> Vec<(String, i64)> {
    let procedures = [
        procedure("tmp-may", 25_000, "Mai"),
        procedure("tmp-both", 18_000, "Mai"),
        procedure("tmp-both", 18_000, "Juin"),
        procedure("tmp-june", 750, "Juin"),
    ];
    let sheets: Vec<String> = sheets.iter().map(|sheet| (*sheet).to_string()).collect();
    amounts_to_map(&procedures, &sheets, &[])
        .into_iter()
        .map(|row| (row.procedure_type_tmp_id, row.amount))
        .collect()
}

#[test]
fn exi_110_an_amount_only_an_unselected_sheet_holds_is_not_asked_for() {
    assert_eq!(
        to_map(&["Mai"]),
        vec![
            ("tmp-may".to_string(), 25_000),
            ("tmp-both".to_string(), 18_000)
        ]
    );
}

#[test]
fn exi_060_an_amount_of_several_selected_sheets_is_asked_for_once() {
    assert_eq!(
        to_map(&["Mai", "Juin"]),
        vec![
            ("tmp-may".to_string(), 25_000),
            ("tmp-both".to_string(), 18_000),
            ("tmp-june".to_string(), 750)
        ]
    );
}
