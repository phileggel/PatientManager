#![cfg(feature = "dev-fixtures")]
//! What an import would delete, told before it and confirmed
//! (`docs/spec/core/excel-import.md`, EXI-168 to EXI-174), from the workbook's file to an
//! in-memory SQLite database.

use std::collections::HashMap;
use std::sync::Arc;

use chrono::NaiveDate;
use patient_manager_app::context::procedure::{
    PaymentMethod, ProcedureService, ProcedureStatus, SqliteProcedureRepository,
};
use patient_manager_app::shared::event_bus::EventBus;
use patient_manager_app::use_cases::excel_import::{
    ExcelImportError, ExcelParserService, ParseExcelResponse, RefusedSheetReason, SheetsToImport,
};

#[allow(dead_code, reason = "this file imports with the deletions it confirms")]
#[path = "common/excel_import.rs"]
mod excel_import;
use excel_import::{build_ctx, Ctx};

/// The monthly sheets of these months, each with as many rows as said, of one patient.
async fn workbook(months: &[(&str, u32, u32)]) -> anyhow::Result<ParseExcelResponse> {
    let mut workbook = rust_xlsxwriter::Workbook::new();
    for (name, number, rows) in months {
        let sheet = workbook.add_worksheet().set_name(*name)?;
        let header = [
            "CODE", "NOM", "NOM SECU", "CAISSE", "ADRESSE", "TARIF", "DATE",
        ];
        for (column, label) in (0..).zip(header) {
            sheet.write_string(0, column, label)?;
        }
        for line in 1..=*rows {
            let date = format!("{line:02}/{number:02}/2026");
            for (column, cell) in (0..).zip(["", "Paula", "", "", "", "50", &date]) {
                sheet.write_string(line, column, cell)?;
            }
        }
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("paul.xlsx");
    workbook.save(&path)?;
    Ok(ExcelParserService::parse_excel(&path).await?.into())
}

/// Procedures of 2026-`month` recorded before the import, whoever typed them.
async fn record(ctx: &Ctx, month: u32, count: u32) -> anyhow::Result<()> {
    let repository = Arc::new(SqliteProcedureRepository::new(ctx.pool.clone()));
    let procedures = ProcedureService::new(repository, Arc::new(EventBus::new()));
    let name = format!("Recorded in {month}");
    let patient = ctx.patients.create_patient(Some(name), None).await?;
    for day in 1..=count {
        let date = NaiveDate::from_ymd_opt(2026, month, day).expect("a day");
        let created = procedures.create_procedure(
            patient.id.clone(),
            None,
            ctx.visit.clone(),
            date,
            60_000,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::Created,
        );
        created.await?;
    }
    Ok(())
}

/// The billed amounts of a month's procedures: 60 € recorded before, 50 € from the workbook.
async fn amounts(ctx: &Ctx, month: u32) -> anyhow::Result<Vec<i64>> {
    let query = "SELECT billed_amount FROM \"procedure\" WHERE procedure_date LIKE $1 || '%'";
    Ok(sqlx::query_scalar(query)
        .bind(format!("2026-{month:02}"))
        .fetch_all(&ctx.pool)
        .await?)
}

fn mapping(ctx: &Ctx, parsed: &ParseExcelResponse) -> HashMap<String, String> {
    let rows = parsed.procedures.iter();
    rows.map(|row| (row.procedure_type_tmp_id.clone(), ctx.visit.clone()))
        .collect()
}

async fn told(ctx: &Ctx, parsed: &ParseExcelResponse) -> anyhow::Result<SheetsToImport> {
    Ok((ctx.import)
        .read_sheets_to_import(parsed, None, &parsed.sheets)
        .await?)
}

/// Imports every sheet, once the user confirmed what they were told.
async fn import_confirmed(
    ctx: &Ctx,
    parsed: ParseExcelResponse,
    told: SheetsToImport,
) -> Result<(), ExcelImportError> {
    let types = mapping(ctx, &parsed);
    let sheets = parsed.sheets.clone();
    let confirmed = (told.sheets.into_iter())
        .map(|month| (month.sheet, month.procedures_to_delete))
        .collect();
    let imported = ctx.import.execute_import(parsed, types, sheets, confirmed);
    imported.await.map(drop)
}

#[tokio::test]
async fn exi_s33_procedures_typed_by_hand_would_be_lost() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    record(&ctx, 1, 14).await?;
    let parsed = workbook(&[("Janvier", 1, 12)]).await?;

    let told = told(&ctx, &parsed).await?;

    assert_eq!(told.procedures_to_delete, 14);
    assert_eq!(told.sheets[0].sheet, "Jan");
    assert_eq!(told.sheets[0].procedures_to_delete, 14);
    assert_eq!(amounts(&ctx, 1).await?, [60_000; 14]);
    Ok(())
}

#[tokio::test]
async fn exi_s34_a_corrected_workbook_replaces_two_months() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    for (month, count) in [(1, 14), (2, 1), (3, 3)] {
        record(&ctx, month, count).await?;
    }
    sqlx::query(
        "UPDATE \"procedure\" SET payment_status = 'DIRECTLY_PAYED' WHERE procedure_date LIKE '2026-02%'",
    )
    .execute(&ctx.pool)
    .await?;
    let months = [("Jan", 1, 5), ("Fév", 2, 5), ("Mars", 3, 5), ("Avr", 4, 5)];
    let parsed = workbook(&months).await?;

    let told = told(&ctx, &parsed).await?;
    let said: Vec<_> = (told.sheets.iter())
        .map(|month| {
            (
                month.sheet.as_str(),
                month.refused,
                month.procedures_to_delete,
            )
        })
        .collect();
    assert_eq!(
        said,
        [
            ("Jan", None, 14),
            ("Fév", Some(RefusedSheetReason::MonthBlocked), 0),
            ("Mars", None, 3),
            ("Avr", None, 0),
        ]
    );
    assert_eq!(told.procedures_to_delete, 17);

    import_confirmed(&ctx, parsed, told).await?;

    for month in [1, 3, 4] {
        assert_eq!(amounts(&ctx, month).await?, [50_000; 5], "month {month}");
    }
    assert_eq!(amounts(&ctx, 2).await?, [60_000]);
    Ok(())
}

#[tokio::test]
async fn exi_s35_a_month_with_nothing_recorded() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let parsed = workbook(&[("Mai", 5, 10)]).await?;

    let told = told(&ctx, &parsed).await?;
    assert_eq!(told.procedures_to_delete, 0);

    import_confirmed(&ctx, parsed, told).await?;
    assert_eq!(amounts(&ctx, 5).await?.len(), 10);
    Ok(())
}

#[tokio::test]
async fn exi_174_more_to_delete_than_confirmed_writes_nothing() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    record(&ctx, 1, 2).await?;
    let parsed = workbook(&[("Jan", 1, 5), ("Mai", 5, 5)]).await?;
    let told = told(&ctx, &parsed).await?;
    record(&ctx, 1, 1).await?;
    let patients = ctx.patients.get_all_patients().await?.len();

    let refused = import_confirmed(&ctx, parsed, told).await;

    assert!(matches!(
        refused,
        Err(ExcelImportError::DeletionNotConfirmed)
    ));
    assert_eq!(amounts(&ctx, 1).await?, [60_000; 3]);
    assert_eq!(amounts(&ctx, 5).await?.len(), 0);
    assert_eq!(ctx.patients.get_all_patients().await?.len(), patients);
    Ok(())
}

#[tokio::test]
async fn exi_168_a_sheet_whose_rows_are_all_left_out_deletes_nothing() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    record(&ctx, 1, 2).await?;
    // Its rows are dated in February.
    let parsed = workbook(&[("Jan", 2, 3)]).await?;

    let told = told(&ctx, &parsed).await?;

    assert_eq!(
        told.sheets[0].refused,
        Some(RefusedSheetReason::NoAcceptedRow)
    );
    assert_eq!(told.sheets[0].procedures_to_delete, 0);
    Ok(())
}

#[tokio::test]
async fn exi_173_once_mapped_a_month_the_import_refuses_loses_nothing() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    record(&ctx, 1, 2).await?;
    let parsed = workbook(&[("Jan", 1, 3)]).await?;
    let read = |types| (ctx.import).read_sheets_to_import(&parsed, Some(types), &parsed.sheets);

    assert_eq!(read(mapping(&ctx, &parsed)).await?.procedures_to_delete, 2);
    assert_eq!(read(HashMap::new()).await?.procedures_to_delete, 0);
    Ok(())
}

#[tokio::test]
async fn exi_169_numbers_that_cannot_be_read_are_an_error() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let parsed = workbook(&[("Jan", 1, 3)]).await?;
    ctx.pool.close().await;

    let read = (ctx.import).read_sheets_to_import(&parsed, None, &parsed.sheets);

    assert!(matches!(read.await, Err(ExcelImportError::ImportFailed)));
    Ok(())
}

#[tokio::test]
async fn exi_180_the_types_are_checked_before_the_deletions() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    record(&ctx, 1, 2).await?;
    let parsed = workbook(&[("Jan", 1, 3)]).await?;
    let gone = (parsed.procedures.iter())
        .map(|row| (row.procedure_type_tmp_id.clone(), "gone".to_string()))
        .collect();
    let sheets = parsed.sheets.clone();

    let refused = ctx
        .import
        .execute_import(parsed, gone, sheets, HashMap::new());

    assert!(matches!(
        refused.await,
        Err(ExcelImportError::ProcedureTypeNotFound { .. })
    ));
    assert_eq!(amounts(&ctx, 1).await?, [60_000; 2]);
    Ok(())
}
