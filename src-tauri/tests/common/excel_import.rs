//! The Excel import on an in-memory SQLite database, for the tests that start from a
//! workbook's file.

use std::sync::Arc;

use patient_manager_app::{
    context::{
        bank::{
            BankEntryService, SqliteBankAccountRepository, SqliteBankEntryLinkRepository,
            SqliteBankEntryRepository,
        },
        fund::{
            FundPaymentService, FundService, SqliteFundPaymentRepository, SqliteFundRepository,
        },
        patient::{PatientService, SqlitePatientRepository},
        procedure::{
            ProcedureService, ProcedureTypeService, SqliteProcedureRefundRepository,
            SqliteProcedureRepository, SqliteProcedureTypeRepository,
        },
    },
    shared::{event_bus::EventBus, uow::SqlxTransactionManager},
    use_cases::excel_import::{
        BlockedMonthReader, ExcelImportOrchestrator, ImportExecutionResult, ParseExcelResponse,
    },
};
use sqlx::sqlite::{SqlitePool, SqlitePoolOptions};

pub struct Ctx {
    pub import: ExcelImportOrchestrator,
    pub patients: Arc<PatientService>,
    pub visit: String,
    pub pool: SqlitePool,
}

pub async fn build_ctx() -> anyhow::Result<Ctx> {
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
        patients,
        visit: visit.id,
        pool,
    })
}

/// Imports these sheets, every amount given one type.
pub async fn import_sheets(
    ctx: &Ctx,
    parsed: ParseExcelResponse,
    sheets: &[&str],
) -> anyhow::Result<ImportExecutionResult> {
    let types = parsed
        .procedures
        .iter()
        .map(|row| (row.procedure_type_tmp_id.clone(), ctx.visit.clone()))
        .collect();
    let deletions = (sheets.iter())
        .map(|sheet| (sheet.to_string(), u32::MAX))
        .collect();
    let sheets = sheets.iter().map(|sheet| sheet.to_string()).collect();
    Ok(ctx
        .import
        .execute_import(parsed, types, sheets, deletions)
        .await?)
}
