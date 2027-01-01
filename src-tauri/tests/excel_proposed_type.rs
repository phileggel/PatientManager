//! What the import proposes for each amount (`docs/spec/core/excel-import.md`, EXI-252), on
//! an in-memory SQLite database.

use std::sync::Arc;

use patient_manager_app::{
    shared::import_memory::{SaveExcelAmountMappingRequest, SqliteExcelAmountMappingRepository},
    use_cases::excel_import::{AmountMappingOrchestrator, ExcelImportError, ExcelProcedure},
};
use sqlx::sqlite::{SqlitePool, SqlitePoolOptions};

/// A row of the sheet of May.
fn row(amount: i64) -> ExcelProcedure {
    ExcelProcedure {
        patient_name: "Claire Exemple".to_string(),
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
async fn remembered() -> (AmountMappingOrchestrator, SqlitePool) {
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
    let step = AmountMappingOrchestrator::new(Arc::new(SqliteExcelAmountMappingRepository::new(
        pool.clone(),
    )));
    let mapping = SaveExcelAmountMappingRequest {
        amount: 40_000,
        procedure_type_id: "type-1".to_string(),
    };
    step.save_mappings(vec![mapping])
        .await
        .expect("mapping saved");
    (step, pool)
}

async fn run(pool: &SqlitePool, statement: &'static str) {
    sqlx::query(statement).execute(pool).await.expect("run");
}

/// The proposed types of a workbook's amounts, and whether the saved mappings were read.
async fn proposed(step: &AmountMappingOrchestrator, amounts: &[i64]) -> (Vec<String>, bool) {
    let rows: Vec<ExcelProcedure> = (amounts.iter()).map(|amount| row(*amount)).collect();
    let answer = step.read_amounts_to_map(&rows, &["Mai".to_string()]).await;
    let types = (answer.amounts.into_iter())
        .map(|row| row.proposed_type_id)
        .collect();
    (types, answer.saved_mappings_read)
}

#[tokio::test]
async fn exi_s11_mappings_that_cannot_be_read_propose_the_reserved_type_and_stay() {
    let (step, pool) = remembered().await;
    run(
        &pool,
        "ALTER TABLE excel_amount_type_mapping RENAME TO unread",
    )
    .await;

    let unread = proposed(&step, &[40_000]).await;
    run(
        &pool,
        "ALTER TABLE unread RENAME TO excel_amount_type_mapping",
    )
    .await;
    let a_month_later = proposed(&step, &[40_000]).await;

    assert_eq!(unread, (vec!["import-pdf".to_string()], false));
    assert_eq!(a_month_later, (vec!["type-1".to_string()], true));
}

#[tokio::test]
async fn exi_s12_a_known_amount_is_proposed_its_type_and_a_new_one_the_reserved_type() {
    let (step, _pool) = remembered().await;

    let (types, _) = proposed(&step, &[40_000, 55_000]).await;

    assert_eq!(types, ["type-1", "import-pdf"]);
}

#[tokio::test]
async fn exi_s13_a_deleted_type_is_not_proposed() {
    let (step, pool) = remembered().await;
    run(&pool, "DELETE FROM procedure_type WHERE id = 'type-1'").await;

    let (types, _) = proposed(&step, &[40_000]).await;

    assert_eq!(types, ["import-pdf"]);
}

#[tokio::test]
async fn a_mapping_that_cannot_be_saved_is_answered_as_a_database_error() {
    let (step, pool) = remembered().await;
    run(&pool, "DROP TABLE excel_amount_type_mapping").await;

    let mapping = SaveExcelAmountMappingRequest {
        amount: 55_000,
        procedure_type_id: "type-2".to_string(),
    };
    let result = step.save_mappings(vec![mapping]).await;

    assert!(matches!(result, Err(ExcelImportError::DatabaseError)));
}

#[tokio::test]
async fn exi_232_an_amount_whose_save_fails_keeps_its_former_type() {
    let (step, pool) = remembered().await;
    for event in [
        "CREATE TRIGGER refused_insert BEFORE INSERT ON excel_amount_type_mapping
         BEGIN SELECT RAISE(ABORT, 'refused'); END",
        "CREATE TRIGGER refused_update BEFORE UPDATE ON excel_amount_type_mapping
         BEGIN SELECT RAISE(ABORT, 'refused'); END",
    ] {
        run(&pool, event).await;
    }

    let mapping = SaveExcelAmountMappingRequest {
        amount: 40_000,
        procedure_type_id: "type-2".to_string(),
    };
    let result = step.save_mappings(vec![mapping]).await;

    assert!(matches!(result, Err(ExcelImportError::DatabaseError)));
    assert_eq!(
        proposed(&step, &[40_000]).await,
        (vec!["type-1".to_string()], true)
    );
}

/// EXI-S30 — the former default type is no longer a choice: it recorded the reserved type.
#[tokio::test]
async fn exi_s30_an_amount_remembered_with_the_former_choice_is_proposed_the_reserved_type() {
    let (step, pool) = remembered().await;
    run(
        &pool,
        "UPDATE excel_amount_type_mapping SET procedure_type_id = 'imported-from-excel'",
    )
    .await;

    assert_eq!(
        proposed(&step, &[40_000]).await,
        (vec!["import-pdf".to_string()], true)
    );
}
