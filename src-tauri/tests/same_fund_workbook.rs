#![cfg(feature = "dev-fixtures")]
//! Integration test for a workbook that spells a recorded fund in another way
//! (`docs/spec/core/excel-import.md`, EXI-090), from the file to an in-memory SQLite
//! database.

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
        BlockedMonthReader, ExcelImportOrchestrator, ExcelParserService, ParseExcelResponse,
    },
};
use sqlx::sqlite::{SqlitePool, SqlitePoolOptions};

const RECORDED: &str = "MUTUELLE GENERALE";

struct Ctx {
    import: ExcelImportOrchestrator,
    funds: Arc<FundService>,
    types: Arc<ProcedureTypeService>,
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
    let entries = Arc::new(BankEntryService::new(
        Arc::new(SqliteBankEntryRepository::new(pool.clone())),
        Arc::new(SqliteBankAccountRepository::new(pool.clone())),
        bus,
    ));
    let import = ExcelImportOrchestrator::new(
        patients.clone(),
        funds.clone(),
        procedures.clone(),
        types.clone(),
        BlockedMonthReader {
            procedures,
            patients,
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
        types,
        pool,
    })
}

/// A workbook with these identifiers on its `Secu` sheet, and one January row for each
/// of `rows`, the fund as the row spells it.
async fn workbook(secu: &[&str], rows: &[&str]) -> anyhow::Result<ParseExcelResponse> {
    let mut workbook = rust_xlsxwriter::Workbook::new();
    let sheet = workbook.add_worksheet().set_name("Secu")?;
    for (row, identifier) in (0..).zip(secu) {
        sheet.write_string(row, 0, *identifier)?;
        sheet.write_string(row, 1, *identifier)?;
    }
    let january = workbook.add_worksheet().set_name("Jan")?;
    let header = [
        "CODE", "NOM", "NOM SECU", "CAISSE", "ADRESSE", "TARIF", "DATE",
    ];
    for (column, label) in (0..).zip(header) {
        january.write_string(0, column, label)?;
    }
    for (row, fund) in (1..).zip(rows) {
        let date = format!("{:02}/01/2026", row + 4);
        let cells = ["2000000000001", "CLAIRE EXEMPLE", "", fund, "", "50", &date];
        for (column, cell) in (0..).zip(cells) {
            january.write_string(row, column, cell)?;
        }
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("paul.xlsx");
    workbook.save(&path)?;
    Ok(ExcelParserService::parse_excel(&path).await?.into())
}

/// Imports January; answers how many funds it created and the fund of each procedure.
async fn import(ctx: &Ctx, parsed: ParseExcelResponse) -> anyhow::Result<(u32, Vec<String>)> {
    let visit = ctx
        .types
        .add_procedure_type("Visite".to_string(), 50_000, None)
        .await?;
    let types = parsed
        .procedures
        .iter()
        .map(|row| (row.procedure_type_tmp_id.clone(), visit.id.clone()))
        .collect();
    let result = ctx
        .import
        .execute_import(parsed, types, vec!["Jan".to_string()])
        .await?;
    let of_procedures = sqlx::query_scalar(
        "SELECT f.fund_identifier FROM \"procedure\" p JOIN fund f ON f.id = p.fund_id",
    )
    .fetch_all(&ctx.pool)
    .await?;
    Ok((result.funds_created, of_procedures))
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
    let parsed = workbook(&["Mutuelle générale"], &["mutuelle générale"; 3]).await?;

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
    let parsed = workbook(&spellings, &spellings).await?;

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
    let parsed = workbook(&spellings, &["Mutuelle générale"]).await?;

    let (created, of_procedures) = import(&ctx, parsed).await?;

    assert_eq!(created, 0);
    assert_eq!(of_procedures, ["Mutuelle générale"]);
    Ok(())
}
