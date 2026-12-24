//! What the import proposes for each amount (`docs/spec/core/excel-import.md`, EXI-252), on
//! an in-memory SQLite database.

use patient_manager_app::{
    shared::import_memory::{
        ExcelAmountMappingRepository, SaveExcelAmountMappingRequest,
        SqliteExcelAmountMappingRepository,
    },
    use_cases::excel_import::{read_amounts_to_map, ExcelProcedure},
};
use sqlx::sqlite::{SqlitePool, SqlitePoolOptions};

/// A row of the sheet of May.
fn row(amount: i64) -> ExcelProcedure {
    ExcelProcedure {
        patient_temp_id: "tmp-patient".to_string(),
        fund_temp_id: None,
        procedure_type_tmp_id: format!("tmp-{amount}"),
        amount,
        procedure_date: "2026-05-15".to_string(),
        sheet_month: "Mai".to_string(),
        payment_method: None,
        confirmed_payment_date: None,
        paid_amount: None,
        awaited_amount: None,
        source_row: 2,
    }
}

/// A database with two procedure types, where 40 € was mapped to the first one.
async fn remembered() -> (SqliteExcelAmountMappingRepository, SqlitePool) {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .expect("in-memory database");
    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .expect("migrations");
    run(
        &pool,
        "INSERT INTO procedure_type (id, name, default_amount)
         VALUES ('type-1', 'Consultation', 40000), ('type-2', 'Visite', 40000)",
    )
    .await;
    let repository = SqliteExcelAmountMappingRepository::new(pool.clone());
    let mapping = SaveExcelAmountMappingRequest {
        amount: 40_000,
        procedure_type_id: "type-1".to_string(),
    };
    repository
        .save_mappings(vec![mapping])
        .await
        .expect("mapping saved");
    (repository, pool)
}

async fn run(pool: &SqlitePool, statement: &'static str) {
    sqlx::query(statement).execute(pool).await.expect("run");
}

/// The proposed types of a workbook's amounts, and whether the saved mappings were read.
async fn proposed(
    repository: &SqliteExcelAmountMappingRepository,
    amounts: &[i64],
) -> (Vec<String>, bool) {
    let rows: Vec<ExcelProcedure> = (amounts.iter()).map(|amount| row(*amount)).collect();
    let answer = read_amounts_to_map(repository, &rows, &["Mai".to_string()]).await;
    let types = (answer.amounts.into_iter())
        .map(|row| row.proposed_type_id)
        .collect();
    (types, answer.saved_mappings_read)
}

#[tokio::test]
async fn exi_s11_mappings_that_cannot_be_read_propose_the_reserved_type_and_stay() {
    let (repository, pool) = remembered().await;
    run(
        &pool,
        "ALTER TABLE excel_amount_type_mapping RENAME TO unread",
    )
    .await;

    let unread = proposed(&repository, &[40_000]).await;
    run(
        &pool,
        "ALTER TABLE unread RENAME TO excel_amount_type_mapping",
    )
    .await;
    let a_month_later = proposed(&repository, &[40_000]).await;

    assert_eq!(unread, (vec!["import-pdf".to_string()], false));
    assert_eq!(a_month_later, (vec!["type-1".to_string()], true));
}

#[tokio::test]
async fn exi_s12_a_known_amount_is_proposed_its_type_and_a_new_one_the_reserved_type() {
    let (repository, _pool) = remembered().await;

    let (types, _) = proposed(&repository, &[40_000, 55_000]).await;

    assert_eq!(types, ["type-1", "import-pdf"]);
}

#[tokio::test]
async fn exi_s13_a_deleted_type_is_not_proposed() {
    let (repository, pool) = remembered().await;
    run(&pool, "DELETE FROM procedure_type WHERE id = 'type-1'").await;

    let (types, _) = proposed(&repository, &[40_000]).await;

    assert_eq!(types, ["import-pdf"]);
}
