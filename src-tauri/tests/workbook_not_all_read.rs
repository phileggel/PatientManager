#![cfg(feature = "dev-fixtures")]
//! What the Excel import could not read is named, and changes nothing recorded
//! (`docs/spec/core/excel-import.md`), from the workbook's file to an in-memory SQLite
//! database.

use patient_manager_app::use_cases::excel_import::{
    ExcelParserService, ImportExecutionResult, ImportOutcome, LeftOut, ParseExcelResponse,
    RefusedSheet, RefusedSheetReason, SkipReason, SkippedRow, UnreadSheet, UnreadSheetReason,
};

#[path = "common/excel_import.rs"]
mod excel_import;
use excel_import::{build_ctx, import_sheets, Ctx};

const HEADER: [&str; 12] = [
    "CODE",
    "NOM",
    "NOM SECU",
    "CAISSE",
    "ADRESSE",
    "TARIF",
    "DATE",
    "ENVOI",
    "T",
    "REMBSE",
    "Versé",
    "En attente",
];

type Line = [String; 12];

/// The header row, one title replaced.
fn header_with(title: &str, instead: &str) -> Line {
    HEADER.map(|label| if label == title { instead } else { label }.to_string())
}

fn header() -> Line {
    HEADER.map(str::to_string)
}

/// Claire's row for a day, `DD/MM`, of 2026.
fn row(day: &str, paid: &str) -> Line {
    row_of("2000000000001", "CLAIRE EXEMPLE", day, paid)
}

fn row_of(code: &str, name: &str, day: &str, paid: &str) -> Line {
    let date = format!("{day}/2026");
    ["", "", "", "", "", "50", &date, "", "CB", "", paid, "12"]
        .map(str::to_string)
        .into_iter()
        .enumerate()
        .map(|(column, cell)| match column {
            0 => code.to_string(),
            1 => name.to_string(),
            _ => cell,
        })
        .collect::<Vec<_>>()
        .try_into()
        .expect("twelve cells")
}

/// `count` rows of Claire in a month, each on its own day.
fn rows(month: u32, count: u32) -> Vec<Line> {
    (1..=count)
        .map(|day| row(&format!("{day:02}/{month:02}"), "10"))
        .collect()
}

/// A sheet's lines, the header first.
fn sheet(header: Line, rows: Vec<Line>) -> Vec<Line> {
    std::iter::once(header).chain(rows).collect()
}

/// A workbook with these sheets, read back from its file. An empty text writes no cell.
async fn workbook(sheets: &[(&str, Vec<Line>)]) -> anyhow::Result<ParseExcelResponse> {
    let mut workbook = rust_xlsxwriter::Workbook::new();
    for (name, lines) in sheets {
        let sheet = workbook.add_worksheet().set_name(*name)?;
        for (r, line) in (0..).zip(lines) {
            for (c, cell) in (0..).zip(line).filter(|(_, cell)| !cell.is_empty()) {
                sheet.write_string(r, c, cell)?;
            }
        }
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("paul.xlsx");
    workbook.save(&path)?;
    Ok(ExcelParserService::parse_excel(&path).await?.into())
}

/// Imports the sheets the user is offered, all selected.
async fn import(ctx: &Ctx, parsed: ParseExcelResponse) -> anyhow::Result<ImportExecutionResult> {
    let offered = parsed.sheets.clone();
    let offered: Vec<&str> = offered.iter().map(String::as_str).collect();
    import_sheets(ctx, parsed, &offered).await
}

/// How many procedures a month, `YYYY-MM`, holds.
async fn count(ctx: &Ctx, month: &str) -> anyhow::Result<i64> {
    Ok(
        sqlx::query_scalar(
            "SELECT COUNT(*) FROM \"procedure\" WHERE procedure_date LIKE $1 || '%'",
        )
        .bind(month)
        .fetch_one(&ctx.pool)
        .await?,
    )
}

/// The amounts paid of the procedures, in thousandths of a euro.
async fn paid_amounts(ctx: &Ctx) -> anyhow::Result<Vec<Option<i64>>> {
    Ok(
        sqlx::query_scalar("SELECT paid_amount FROM \"procedure\" ORDER BY procedure_date")
            .fetch_all(&ctx.pool)
            .await?,
    )
}

fn refused(sheet: &str, reason: RefusedSheetReason) -> RefusedSheet {
    RefusedSheet {
        sheet: sheet.to_string(),
        reason,
    }
}

fn no_header_row(month: &str, name: &str) -> UnreadSheet {
    UnreadSheet {
        month: month.to_string(),
        reason: UnreadSheetReason::NoHeaderRow {
            name: name.to_string(),
        },
    }
}

/// EXI-S25 — two sheets for January: the month is refused and keeps its procedures.
#[tokio::test]
async fn exi_s25_two_sheets_for_one_month_leave_it_as_it_was() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    import(
        &ctx,
        workbook(&[("Jan", sheet(header(), rows(1, 14)))]).await?,
    )
    .await?;

    let parsed = workbook(&[
        ("Janvier", sheet(header(), rows(1, 3))),
        ("Jan", sheet(header(), rows(1, 5))),
        ("Février", sheet(header(), rows(2, 10))),
    ])
    .await?;
    let result = import(&ctx, parsed).await?;

    assert_eq!(count(&ctx, "2026-01").await?, 14);
    assert_eq!(count(&ctx, "2026-02").await?, 10);
    assert_eq!(result.months_imported, 1);
    assert_eq!(
        result.refused_sheets,
        [refused("Jan", RefusedSheetReason::SeveralSheets)]
    );
    assert_eq!(
        result.unread_sheets,
        [UnreadSheet {
            month: "Jan".to_string(),
            reason: UnreadSheetReason::SeveralSheets {
                names: vec!["Janvier".to_string(), "Jan".to_string()],
            },
        }]
    );
    assert!(!result.missing_sheets.contains(&"Jan".to_string()));
    Ok(())
}

/// EXI-S26 — a mandatory title was changed: the month is refused and keeps its procedures.
#[tokio::test]
async fn exi_s26_a_sheet_with_no_header_row_leaves_its_month_as_it_was() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    import(
        &ctx,
        workbook(&[("Mars", sheet(header(), rows(3, 12)))]).await?,
    )
    .await?;

    let parsed = workbook(&[("Mars", sheet(header_with("TARIF", "PRIX"), rows(3, 4)))]).await?;
    let result = import(&ctx, parsed).await?;

    assert_eq!(count(&ctx, "2026-03").await?, 12);
    assert_eq!(result.unread_sheets, [no_header_row("Mars", "Mars")]);
    assert_eq!(
        result.refused_sheets,
        [refused("Mars", RefusedSheetReason::NoHeaderRow)]
    );
    Ok(())
}

/// EXI-S27 — an amount paid typed as a text skips its row, which the report gives.
#[tokio::test]
async fn exi_s27_an_amount_paid_that_is_no_number_skips_its_row() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    import(
        &ctx,
        workbook(&[("Janvier", sheet(header(), rows(1, 14)))]).await?,
    )
    .await?;
    let mut lines = rows(1, 13);
    lines.push(row("14/01", "45,50"));

    let result = import(
        &ctx,
        workbook(&[("Janvier", sheet(header(), lines))]).await?,
    )
    .await?;

    assert_eq!(result.procedures_deleted, 14);
    assert_eq!(count(&ctx, "2026-01").await?, 13);
    assert_eq!(
        result.skipped_rows,
        [SkippedRow {
            sheet: "Jan".to_string(),
            row_number: 15,
            patient_name: Some("CLAIRE EXEMPLE".to_string()),
            reason: SkipReason::InvalidPaidAmount {
                value: "45,50".to_string(),
            },
        }]
    );
    Ok(())
}

/// EXI-020 — an amount paid is read as the billed one; blank, there is none.
#[tokio::test]
async fn exi_020_an_amount_paid_of_spaces_is_none() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let lines = vec![row("01/01", "  "), row("02/01", ""), row("03/01", " 45.5 ")];

    let result = import(&ctx, workbook(&[("Jan", sheet(header(), lines))]).await?).await?;

    assert_eq!(paid_amounts(&ctx).await?, [None, None, Some(45_500)]);
    assert_eq!(result.skipped_rows, []);
    Ok(())
}

/// EXI-S28 — the amounts paid have another title: none is read, no other column either.
#[tokio::test]
async fn exi_s28_a_column_with_another_title_is_not_read_and_the_report_says_it(
) -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let lines = sheet(header_with("Versé", "Payé"), rows(3, 2));

    let result = import(&ctx, workbook(&[("Mars", lines)]).await?).await?;

    assert_eq!(paid_amounts(&ctx).await?, [None, None]);
    assert_eq!(
        result.skipped_rows,
        [SkippedRow {
            sheet: "Mars".to_string(),
            row_number: 1,
            patient_name: None,
            reason: SkipReason::ColumnNotRead {
                title: "Versé".to_string(),
            },
        }]
    );
    assert_eq!(result.outcome, ImportOutcome::Partial);
    assert_eq!(result.refused_sheets, []);
    Ok(())
}

/// EXI-212, EXI-213 — January was not chosen: its line is not counted. February is refused
/// whole, March is imported with a line and a column less.
#[tokio::test]
async fn exi_212_what_is_left_out_is_counted_for_the_months_the_import_was_given(
) -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let with_a_wrong_date = |mut rows: Vec<Line>| {
        rows.push(row("abc", "10"));
        rows
    };
    let parsed = workbook(&[
        ("Jan", sheet(header(), with_a_wrong_date(rows(1, 2)))),
        ("Fév", sheet(header(), with_a_wrong_date(vec![]))),
        (
            "Mars",
            sheet(header_with("Versé", "Payé"), with_a_wrong_date(rows(3, 2))),
        ),
    ])
    .await?;

    let result = import_sheets(&ctx, parsed, &["Mars"]).await?;

    assert_eq!(result.skipped_rows.len(), 4);
    assert_eq!(
        result.left_out,
        LeftOut {
            months: 1,
            lines: 2,
            columns: 1
        }
    );
    assert_eq!(result.outcome, ImportOutcome::Partial);
    Ok(())
}

/// EXI-S38 — an error in a month that was not chosen: the import is a success.
#[tokio::test]
async fn exi_s38_an_error_in_a_month_not_chosen_leaves_a_success() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let parsed = workbook(&[
        (
            "Janvier",
            sheet(header(), vec![row("01/01", "10"), row("abc", "10")]),
        ),
        ("Mars", sheet(header(), rows(3, 10))),
    ])
    .await?;

    let result = import_sheets(&ctx, parsed, &["Mars"]).await?;

    assert_eq!(count(&ctx, "2026-03").await?, 10);
    assert_eq!(result.outcome, ImportOutcome::Complete);
    Ok(())
}

/// EXI-018 — with no title at its usual place, the column is read, nothing to report.
#[tokio::test]
async fn exi_018_an_untitled_column_is_read_at_its_usual_place() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let lines = sheet(header_with("Versé", ""), rows(3, 1));

    let result = import(&ctx, workbook(&[("Mars", lines)]).await?).await?;

    assert_eq!(paid_amounts(&ctx).await?, [Some(10_000)]);
    assert_eq!(result.skipped_rows, []);
    Ok(())
}

/// EXI-017 — a title is known whatever its case, its accents and its outer spaces.
#[tokio::test]
async fn exi_017_a_title_is_known_whatever_its_case_and_accents() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let lines = sheet(
        header().map(|title| match title.as_str() {
            "CAISSE" => " Caissé ".to_string(),
            "Versé" => "VERSE".to_string(),
            _ => title,
        }),
        rows(3, 1),
    );

    let result = import(&ctx, workbook(&[("Mars", lines)]).await?).await?;

    assert_eq!(paid_amounts(&ctx).await?, [Some(10_000)]);
    assert_eq!(result.unread_sheets, []);
    assert_eq!(result.skipped_rows, []);
    Ok(())
}

/// EXI-211 — a column not read is not a row: a sheet with nothing else is not refused.
#[tokio::test]
async fn exi_211_a_column_not_read_does_not_refuse_an_empty_sheet() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let parsed = workbook(&[
        ("Mars", sheet(header_with("Versé", "Payé"), vec![])),
        ("Avril", vec![]),
    ])
    .await?;

    let result = import(&ctx, parsed).await?;

    assert_eq!(result.skipped_rows.len(), 1);
    assert_eq!(result.refused_sheets, []);
    // EXI-016 — April's sheet has no filled cell: neither read nor reported.
    assert_eq!(result.unread_sheets, []);
    assert!(!result.missing_sheets.contains(&"Avr".to_string()));
    Ok(())
}

/// EXI-220 — a row's number is the sheet's, blank lines above the header included.
#[tokio::test]
async fn exi_220_a_row_is_numbered_as_in_its_sheet() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let blank: Line = Default::default();
    let lines = vec![blank.clone(), blank, header(), row("01/01", "abc")];

    let result = import(&ctx, workbook(&[("Jan", lines)]).await?).await?;

    let numbers: Vec<u32> = result.skipped_rows.iter().map(|r| r.row_number).collect();
    assert_eq!(numbers, [4]);
    Ok(())
}

/// EXI-034, EXI-035 — the rows of a sheet not read tell persons apart, and give no patient.
#[tokio::test]
async fn exi_034_a_sheet_not_read_still_says_who_a_name_can_be() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let parsed = workbook(&[
        (
            "Jan",
            sheet(
                header(),
                vec![
                    row_of("2000000000001", "LEA EXEMPLE", "01/01", ""),
                    row_of("", "LEA EXEMPLE", "02/01", ""),
                ],
            ),
        ),
        (
            "Mars",
            sheet(
                header_with("DATE", "JOUR"),
                vec![
                    row_of("2000000000002", "LEA EXEMPLE", "01/03", ""),
                    row_of("2000000000003", "ZOE EXEMPLE", "02/03", ""),
                ],
            ),
        ),
    ])
    .await?;

    let result = import(&ctx, parsed).await?;

    assert_eq!(result.patients_created, 1);
    assert_eq!(
        result.skipped_rows,
        [SkippedRow {
            sheet: "Jan".to_string(),
            row_number: 3,
            patient_name: Some("LEA EXEMPLE".to_string()),
            reason: SkipReason::NameShared {
                name: "LEA EXEMPLE".to_string(),
            },
        }]
    );
    Ok(())
}

/// EXI-033 — the one person a name can be, whose SSN only a sheet not read gives, takes
/// the row.
#[tokio::test]
async fn exi_033_a_name_a_sheet_not_read_shares_with_nobody_keeps_its_row() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let parsed = workbook(&[
        (
            "Jan",
            sheet(header(), vec![row_of("", "LEA EXEMPLE", "02/01", "")]),
        ),
        (
            "Mars",
            sheet(
                header_with("DATE", "JOUR"),
                vec![row_of("2000000000002", "LEA EXEMPLE", "01/03", "")],
            ),
        ),
    ])
    .await?;

    let result = import(&ctx, parsed).await?;

    assert_eq!((result.patients_created, result.procedures_created), (1, 1));
    assert_eq!(result.skipped_rows, []);
    assert_eq!(ctx.patients.get_all_patients().await?.len(), 1);
    Ok(())
}

/// EXI-034 — both sheets of a month say who a name can be; EXI-220 — the months not read
/// are given in the year's order.
#[tokio::test]
async fn exi_034_the_two_sheets_of_a_month_say_who_a_name_can_be() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let of = |code: &str| sheet(header(), vec![row_of(code, "LEA EXEMPLE", "01/04", "")]);
    let parsed = workbook(&[
        ("Avril", of("2000000000002")),
        ("Avr", of("2000000000003")),
        ("Fév", sheet(header_with("DATE", "JOUR"), rows(2, 1))),
        (
            "Jan",
            sheet(header(), vec![row_of("", "LEA EXEMPLE", "02/01", "")]),
        ),
    ])
    .await?;

    let result = import(&ctx, parsed).await?;

    assert_eq!(
        (result.skipped_rows.iter())
            .map(|r| &r.reason)
            .collect::<Vec<_>>(),
        [&SkipReason::NameShared {
            name: "LEA EXEMPLE".to_string()
        }]
    );
    let unread: Vec<&str> = (result.unread_sheets.iter())
        .map(|sheet| sheet.month.as_str())
        .collect();
    assert_eq!(unread, ["Fév", "Avr"]);
    Ok(())
}
