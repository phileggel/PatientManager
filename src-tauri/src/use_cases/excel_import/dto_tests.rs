use super::*;
use crate::use_cases::excel_import::amounts_to_map::tests::procedure;

#[test]
fn exi_270_a_parse_answers_its_sheets_once_each_in_month_order() {
    let response = ParseExcelResponse::from(ParsedExcelData {
        patients_listed: true,
        row_ssns: vec![],
        patients: vec![],
        funds: vec![],
        procedures: ["Déc", "Fév", "Août", "Fév", "Avr"]
            .map(|sheet| procedure("tmp-type", 25_000, sheet))
            .to_vec(),
        parsing_issues: ParsingIssues {
            skipped_rows: vec![],
            missing_sheets: vec![],
            unread_sheets: vec![],
        },
    });
    assert_eq!(response.sheets, vec!["Fév", "Avr", "Août", "Déc"]);
}
