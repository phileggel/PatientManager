#![cfg(feature = "dev-fixtures")]
//! The patient's latest procedure once a month is imported again
//! (`docs/spec/core/excel-import.md`, EXI-190), from the workbook's file to an in-memory
//! SQLite database.

use patient_manager_app::use_cases::excel_import::{ExcelParserService, ParseExcelResponse};

#[path = "common/excel_import.rs"]
mod excel_import;
use excel_import::{build_ctx, import_sheets};

/// A monthly row: its SSN, its amount, its date.
type Row = (String, &'static str, String);

const CLAIRE: &str = "2000000000001";

/// A workbook with these monthly sheets, read back from its file.
async fn workbook(months: &[(&str, &[Row])]) -> anyhow::Result<ParseExcelResponse> {
    let mut workbook = rust_xlsxwriter::Workbook::new();
    for (name, rows) in months {
        let month = workbook.add_worksheet().set_name(*name)?;
        let header = [
            "CODE", "NOM", "NOM SECU", "CAISSE", "ADRESSE", "TARIF", "DATE",
        ];
        for (column, label) in (0..).zip(header) {
            month.write_string(0, column, label)?;
        }
        for (line, (ssn, amount, date)) in (1..).zip(*rows) {
            let name = format!("PATIENT {ssn}");
            for (column, cell) in (0..).zip([ssn, name.as_str(), "", "", "", amount, date]) {
                month.write_string(line, column, cell)?;
            }
        }
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("paul.xlsx");
    workbook.save(&path)?;
    Ok(ExcelParserService::parse_excel(&path).await?.into())
}

/// A row of another patient, on each of ten days of February.
fn ten_others() -> Vec<Row> {
    (1..=10)
        .map(|n| {
            (
                format!("20000000001{n:02}"),
                "50",
                format!("{n:02}/02/2026"),
            )
        })
        .collect()
}

#[tokio::test]
async fn exi_s29_a_corrected_month_no_longer_holds_the_patient_s_last_procedure(
) -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let january = [(CLAIRE.to_string(), "40", "15/01/2026".to_string())];
    let corrected = ten_others();
    let mistaken: Vec<Row> = (corrected.iter().cloned())
        .chain([(CLAIRE.to_string(), "55", "12/02/2026".to_string())])
        .collect();
    let first = workbook(&[("Jan", &january), ("Fév", &mistaken)]).await?;
    import_sheets(&ctx, first, &["Jan", "Fév"]).await?;
    let latest = || async {
        let claire = ctx.patients.find_patient_by_ssn(CLAIRE).await?;
        anyhow::Ok(claire.and_then(|claire| claire.latest_procedure_amount))
    };
    assert_eq!(latest().await?, Some(55_000));

    let again = workbook(&[("Jan", &january), ("Fév", &corrected)]).await?;
    import_sheets(&ctx, again, &["Fév"]).await?;

    let in_february: i64 = sqlx::query_scalar(
        r#"SELECT COUNT(*) FROM "procedure" WHERE procedure_date LIKE '2026-02-%'"#,
    )
    .fetch_one(&ctx.pool)
    .await?;
    assert_eq!(in_february, 10);
    assert_eq!(latest().await?, Some(40_000));
    Ok(())
}
