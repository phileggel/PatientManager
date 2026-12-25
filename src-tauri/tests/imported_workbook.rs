#![cfg(feature = "dev-fixtures")]
//! Integration tests of the Excel import (`docs/spec/core/excel-import.md`), from the
//! workbook's file to an in-memory SQLite database.

use std::sync::Arc;

use patient_manager_app::{
    context::{
        bank::{
            BankEntryService, SqliteBankAccountRepository, SqliteBankEntryLinkRepository,
            SqliteBankEntryRepository,
        },
        fund::{
            FundPaymentService, FundRepository, FundService, SqliteFundPaymentRepository,
            SqliteFundRepository,
        },
        patient::{PatientService, SqlitePatientRepository},
        procedure::{
            ProcedureService, ProcedureTypeService, SqliteProcedureRefundRepository,
            SqliteProcedureRepository, SqliteProcedureTypeRepository,
        },
    },
    shared::{event_bus::EventBus, uow::SqlxTransactionManager},
    use_cases::excel_import::{
        BlockedMonthReader, ExcelImportOrchestrator, ExcelParserService, ImportExecutionResult,
        ParseExcelResponse, RefusedSheet, RefusedSheetReason, SkipReason, SkippedRow,
    },
};
use sqlx::sqlite::{SqlitePool, SqlitePoolOptions};

const RECORDED: &str = "MUTUELLE GENERALE";

struct Ctx {
    import: ExcelImportOrchestrator,
    funds: Arc<FundService>,
    patients: Arc<PatientService>,
    visit: String,
    pool: SqlitePool,
}

async fn build_ctx() -> anyhow::Result<Ctx> {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect(":memory:")
        .await?;
    sqlx::migrate!("./migrations").run(&pool).await?;
    let bus = Arc::new(EventBus::new());
    let funds = Arc::new(FundService::new(
        Arc::new(SqliteFundRepository::new(pool.clone())),
        bus.clone(),
    ));
    let payments = Arc::new(FundPaymentService::new(
        Arc::new(SqliteFundPaymentRepository::new(pool.clone())),
        bus.clone(),
    ));
    let procedures = Arc::new(ProcedureService::new(
        Arc::new(SqliteProcedureRepository::new(pool.clone())),
        bus.clone(),
    ));
    let patients = Arc::new(PatientService::new(
        Arc::new(SqlitePatientRepository::new(pool.clone())),
        bus.clone(),
    ));
    let types = Arc::new(ProcedureTypeService::new(
        Arc::new(SqliteProcedureTypeRepository::new(pool.clone())),
        bus.clone(),
    ));
    let visit = types
        .add_procedure_type("Visite".to_string(), 50_000, None)
        .await?;
    let entries = Arc::new(BankEntryService::new(
        Arc::new(SqliteBankEntryRepository::new(pool.clone())),
        Arc::new(SqliteBankAccountRepository::new(pool.clone())),
        bus,
    ));
    let import = ExcelImportOrchestrator::new(
        patients.clone(),
        funds.clone(),
        procedures.clone(),
        types,
        BlockedMonthReader {
            procedures,
            patients: patients.clone(),
            funds: funds.clone(),
            payments,
            bank_entries: entries,
            bank_links: Arc::new(SqliteBankEntryLinkRepository::new(pool.clone())),
            refunds: Arc::new(SqliteProcedureRefundRepository::new(pool.clone())),
        },
        Arc::new(SqlxTransactionManager::new(pool.clone())),
    );
    Ok(Ctx {
        import,
        funds,
        patients,
        visit: visit.id,
        pool,
    })
}

/// The columns of a monthly sheet these tests fill, in the parser's order.
const HEADER: [&str; 10] = [
    "CODE", "NOM", "NOM SECU", "CAISSE", "ADRESSE", "TARIF", "DATE", "ENVOI", "T", "REMBSE",
];

/// Before a value: the cell holds it as a number with no date format, not as a text.
const NUMBER: &str = "number:";

/// Before a serial number: the cell holds it as a date, in the format after the `|`.
const DATE: &str = "date:";

/// A row of a monthly sheet: its fund, its date and its payment date, as typed.
struct Row {
    fund: String,
    date: String,
    paid_on: String,
}

/// `count` rows without a fund, each on the date `date` gives for its day of the month.
fn rows_dated(count: u32, date: impl Fn(u32) -> String) -> Vec<Row> {
    (1..=count)
        .map(|day| Row {
            fund: String::new(),
            date: date(day),
            paid_on: String::new(),
        })
        .collect()
}

/// A workbook with these identifiers on its `Secu` sheet and these monthly sheets, read
/// back from its file.
async fn workbook(secu: &[&str], months: &[(&str, &[Row])]) -> anyhow::Result<ParseExcelResponse> {
    let mut workbook = rust_xlsxwriter::Workbook::new();
    let sheet = workbook.add_worksheet().set_name("Secu")?;
    for (row, identifier) in (0..).zip(secu) {
        sheet.write_string(row, 0, *identifier)?;
        sheet.write_string(row, 1, *identifier)?;
    }
    for (name, rows) in months {
        let month = workbook.add_worksheet().set_name(*name)?;
        for (column, label) in (0..).zip(HEADER) {
            month.write_string(0, column, label)?;
        }
        for (line, row) in (1..).zip(*rows) {
            let cells = [
                "2000000000001",
                "CLAIRE EXEMPLE",
                "",
                &row.fund,
                "",
                "50",
                &row.date,
                "",
                "",
                &row.paid_on,
            ];
            for (column, cell) in (0..).zip(cells) {
                if let Some(number) = cell.strip_prefix(NUMBER) {
                    month.write_number(line, column, number.parse::<f64>()?)?;
                } else if let Some((serial, format)) = cell
                    .strip_prefix(DATE)
                    .and_then(|date| date.split_once('|'))
                {
                    let format = rust_xlsxwriter::Format::new().set_num_format(format);
                    month.write_with_format(line, column, serial.parse::<f64>()?, &format)?;
                } else {
                    month.write_string(line, column, cell)?;
                }
            }
        }
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("paul.xlsx");
    workbook.save(&path)?;
    Ok(ExcelParserService::parse_excel(&path).await?.into())
}

/// A workbook of one January sheet, a row for each fund, spelled as the row spells it.
async fn workbook_of_funds(secu: &[&str], funds: &[&str]) -> anyhow::Result<ParseExcelResponse> {
    let rows: Vec<Row> = (5..)
        .zip(funds)
        .map(|(day, fund)| Row {
            fund: fund.to_string(),
            date: format!("{day:02}/01/2026"),
            paid_on: String::new(),
        })
        .collect();
    workbook(secu, &[("Jan", &rows)]).await
}

/// Imports these sheets, every amount given one type.
async fn import_sheets(
    ctx: &Ctx,
    parsed: ParseExcelResponse,
    sheets: &[&str],
) -> anyhow::Result<ImportExecutionResult> {
    let types = parsed
        .procedures
        .iter()
        .map(|row| (row.procedure_type_tmp_id.clone(), ctx.visit.clone()))
        .collect();
    let sheets = sheets.iter().map(|sheet| sheet.to_string()).collect();
    Ok(ctx.import.execute_import(parsed, types, sheets).await?)
}

/// Imports January; answers how many funds it created and the fund of each procedure.
async fn import(ctx: &Ctx, parsed: ParseExcelResponse) -> anyhow::Result<(u32, Vec<String>)> {
    let result = import_sheets(ctx, parsed, &["Jan"]).await?;
    let of_procedures = sqlx::query_scalar(
        "SELECT f.fund_identifier FROM \"procedure\" p JOIN fund f ON f.id = p.fund_id",
    )
    .fetch_all(&ctx.pool)
    .await?;
    Ok((result.funds_created, of_procedures))
}

/// The dates of the procedures of a month, `YYYY-MM`, in order.
async fn dates_of(ctx: &Ctx, month: &str) -> anyhow::Result<Vec<String>> {
    Ok(sqlx::query_scalar(
        "SELECT procedure_date FROM \"procedure\" WHERE procedure_date LIKE $1 || '%' ORDER BY 1",
    )
    .bind(month)
    .fetch_all(&ctx.pool)
    .await?)
}

async fn recorded(ctx: &Ctx) -> anyhow::Result<Vec<String>> {
    let funds = ctx.funds.read_all_funds().await?;
    Ok(funds.into_iter().map(|f| f.fund_identifier).collect())
}

/// EXI-S10 — the procedures are the recorded fund's, and no fund is added.
#[tokio::test]
async fn exi_s10_a_fund_the_workbook_spells_another_way_is_the_recorded_one() -> anyhow::Result<()>
{
    let ctx = build_ctx().await?;
    ctx.funds
        .create_fund(RECORDED.to_string(), RECORDED.to_string())
        .await?;
    let parsed = workbook_of_funds(&["Mutuelle générale"], &["mutuelle générale"; 3]).await?;

    let (created, of_procedures) = import(&ctx, parsed).await?;

    assert_eq!(created, 0);
    assert_eq!(of_procedures, [RECORDED; 3]);
    assert_eq!(recorded(&ctx).await?, [RECORDED]);
    Ok(())
}

/// EXI-090 — a new fund listed in two spellings is created once, as the first of them.
#[tokio::test]
async fn exi_090_a_new_fund_listed_in_two_spellings_is_created_once() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let spellings = ["Mutuelle générale", RECORDED];
    let parsed = workbook_of_funds(&spellings, &spellings).await?;

    let (created, of_procedures) = import(&ctx, parsed).await?;

    assert_eq!(created, 1);
    assert_eq!(of_procedures, ["Mutuelle générale"; 2]);
    assert_eq!(recorded(&ctx).await?, ["Mutuelle générale"]);
    Ok(())
}

/// EXI-090 — a fund recorded twice, listed in both spellings: each row's procedure goes
/// to the one it spells.
#[tokio::test]
async fn exi_090_a_row_takes_the_fund_spelled_as_it_spells_it() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let spellings = [RECORDED, "Mutuelle générale"];
    let recorded = SqliteFundRepository::new(ctx.pool.clone());
    for spelling in spellings {
        recorded.create_fund(spelling, spelling).await?;
    }
    let parsed = workbook_of_funds(&spellings, &["Mutuelle générale"]).await?;

    let (created, of_procedures) = import(&ctx, parsed).await?;

    assert_eq!(created, 0);
    assert_eq!(of_procedures, ["Mutuelle générale"]);
    Ok(())
}

/// EXI-S14 — a payment date with a short year refuses its row, in every written form.
#[tokio::test]
async fn exi_s14_a_payment_date_with_a_short_year_refuses_its_row() -> anyhow::Result<()> {
    for typed in ["24/02/26", "24-02-26", "26- 02- 24"] {
        let ctx = build_ctx().await?;
        let mut january = rows_dated(14, |day| format!("{day:02}/01/2026"));
        let before = workbook(&[], &[("Jan", &january)]).await?;
        import_sheets(&ctx, before, &["Jan"]).await?;
        january[2].paid_on = typed.to_string();

        let parsed = workbook(&[], &[("Jan", &january)]).await?;
        let result = import_sheets(&ctx, parsed, &["Jan"]).await?;

        let refused = SkippedRow {
            sheet: "Jan".to_string(),
            row_number: 4,
            reason: SkipReason::InvalidConfirmedPaymentDate {
                value: typed.to_string(),
            },
        };
        assert_eq!(result.skipped_rows, [refused]);
        let kept = dates_of(&ctx, "2026-01").await?;
        assert_eq!(kept.len(), 13);
        assert!(!kept.contains(&"2026-01-03".to_string()));
    }
    Ok(())
}

/// EXI-S15 — a month whose every date has a short year is refused and kept, and does not
/// decide the workbook's year.
#[tokio::test]
async fn exi_s15_a_month_of_short_years_is_refused_and_the_other_imported() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let recorded = rows_dated(14, |day| format!("{day:02}/01/2026"));
    let before = workbook(&[], &[("Jan", &recorded)]).await?;
    import_sheets(&ctx, before, &["Jan"]).await?;
    let january_before = dates_of(&ctx, "2026-01").await?;
    let january = rows_dated(14, |day| format!("{day:02}/01/26"));
    let february = rows_dated(10, |day| format!("{day:02}/02/2026"));

    let parsed = workbook(&[], &[("Jan", &january), ("Fév", &february)]).await?;
    // The window offers no sheet the parse skipped whole.
    let result = import_sheets(&ctx, parsed, &["Fév"]).await?;

    let refused: Vec<SkippedRow> = (1..=14)
        .map(|day| SkippedRow {
            sheet: "Jan".to_string(),
            row_number: day + 1,
            reason: SkipReason::UnrecognizedDateFormat {
                value: format!("{day:02}/01/26"),
            },
        })
        .collect();
    assert_eq!(result.skipped_rows, refused);
    let kept = RefusedSheet {
        sheet: "Jan".to_string(),
        reason: RefusedSheetReason::NoAcceptedRow,
    };
    assert_eq!(result.refused_sheets, [kept]);
    assert_eq!(january_before.len(), 14);
    assert_eq!(dates_of(&ctx, "2026-01").await?, january_before);
    assert_eq!(dates_of(&ctx, "2026-02").await?.len(), 10);
    Ok(())
}

/// EXI-S16 — a payment date of digits alone, a text or a number, refuses its row.
#[tokio::test]
async fn exi_s16_a_payment_date_of_digits_alone_refuses_its_row() -> anyhow::Result<()> {
    for typed in ["240226".to_string(), format!("{NUMBER}240226")] {
        let ctx = build_ctx().await?;
        let mut january = rows_dated(14, |day| format!("{day:02}/01/2026"));
        january[2].paid_on = typed;

        let parsed = workbook(&[], &[("Jan", &january)]).await?;
        let result = import_sheets(&ctx, parsed, &["Jan"]).await?;

        let refused = SkippedRow {
            sheet: "Jan".to_string(),
            row_number: 4,
            reason: SkipReason::InvalidConfirmedPaymentDate {
                value: "240226".to_string(),
            },
        };
        assert_eq!(result.skipped_rows, [refused]);
        let kept = dates_of(&ctx, "2026-01").await?;
        assert_eq!(kept.len(), 13);
        assert!(!kept.contains(&"2026-01-03".to_string()));
    }
    Ok(())
}

/// EXI-S17 — a procedure date that lost its date format is refused, until it has it back.
#[tokio::test]
async fn exi_s17_a_procedure_date_without_its_format_refuses_its_row() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let mut january = rows_dated(14, |day| format!("{day:02}/01/2026"));
    january[11].date = format!("{NUMBER}46034");

    let parsed = workbook(&[], &[("Jan", &january)]).await?;
    let result = import_sheets(&ctx, parsed, &["Jan"]).await?;

    let refused = SkippedRow {
        sheet: "Jan".to_string(),
        row_number: 13,
        reason: SkipReason::UnrecognizedDateFormat {
            value: "46034".to_string(),
        },
    };
    assert_eq!(result.skipped_rows, [refused]);
    let kept = dates_of(&ctx, "2026-01").await?;
    assert_eq!(kept.len(), 13);
    assert!(!kept.contains(&"2026-01-12".to_string()));

    january[11].date = format!("{DATE}46034|dd/mm/yyyy");
    let corrected = workbook(&[], &[("Jan", &january)]).await?;
    import_sheets(&ctx, corrected, &["Jan"]).await?;
    assert_eq!(dates_of(&ctx, "2026-01").await?.len(), 14);
    Ok(())
}

/// EXI-022 — a cell Excel holds as a date is read as that date, whatever its date format.
#[tokio::test]
async fn exi_022_a_cell_held_as_a_date_is_imported() -> anyhow::Result<()> {
    for format in ["dd/mm/yyyy", "d/m/yy", "[$-40C]d mmmm yyyy;@"] {
        let ctx = build_ctx().await?;
        // 46023 is 01/01/2026.
        let mut january = rows_dated(14, |day| format!("{DATE}{}|{format}", 46022 + day));
        january[2].paid_on = format!("{DATE}46077|{format}");

        let parsed = workbook(&[], &[("Jan", &january)]).await?;
        let paid_on = parsed.procedures[2].confirmed_payment_date.clone();
        let result = import_sheets(&ctx, parsed, &["Jan"]).await?;

        assert_eq!(paid_on.as_deref(), Some("2026-02-24"), "{format}");
        assert_eq!(result.skipped_rows, []);
        let expected: Vec<String> = (1..=14).map(|day| format!("2026-01-{day:02}")).collect();
        assert_eq!(dates_of(&ctx, "2026-01").await?, expected);
    }
    Ok(())
}

/// PAT-S6 — the SSN finds the patient whatever the name the workbook gives; the name stays.
#[tokio::test]
async fn pat_s6_the_ssn_finds_the_patient_whatever_the_name() -> anyhow::Result<()> {
    let ctx = build_ctx().await?;
    let claire = ctx
        .patients
        .create_patient(
            Some("Claire".to_string()),
            Some("2000000000001".to_string()),
        )
        .await?;
    let january = rows_dated(3, |day| format!("{day:02}/01/2026"));

    let parsed = workbook(&[], &[("Jan", &january)]).await?;
    import_sheets(&ctx, parsed, &["Jan"]).await?;

    let of_procedures: Vec<String> = sqlx::query_scalar("SELECT patient_id FROM \"procedure\"")
        .fetch_all(&ctx.pool)
        .await?;
    assert_eq!(of_procedures, vec![claire.id; 3]);
    let recorded = ctx.patients.get_all_patients().await?;
    let names: Vec<_> = recorded.into_iter().map(|p| p.name).collect();
    assert_eq!(names, [Some("Claire".to_string())]);
    Ok(())
}
