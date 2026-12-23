//! Integration test of the dashboard's figures (#426) on an in-memory SQLite database.

use std::sync::Arc;

use chrono::NaiveDate;
use patient_manager_app::{
    context::procedure::{
        PaymentMethod, ProcedureService, ProcedureStatus, ProcedureTypeService,
        SqliteProcedureRepository, SqliteProcedureTypeRepository,
    },
    shared::event_bus::EventBus,
};
use sqlx::sqlite::SqlitePoolOptions;

#[tokio::test]
async fn test_426_a_stored_procedure_counts_in_the_month_and_category_it_was_billed_in() {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect(":memory:")
        .await
        .expect("in-memory SQLite pool");
    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .expect("migrations");
    sqlx::query("INSERT INTO patient (id, is_anonymous, name) VALUES ('patient-1', 0, 'Ana')")
        .execute(&pool)
        .await
        .expect("a patient");
    let bus = Arc::new(EventBus::new());
    let types = ProcedureTypeService::new(
        Arc::new(SqliteProcedureTypeRepository::new(pool.clone())),
        bus.clone(),
    );
    let procedures = ProcedureService::new(Arc::new(SqliteProcedureRepository::new(pool)), bus);
    let visit = types
        .add_procedure_type("Visit".into(), 0, Some("Care".into()))
        .await
        .expect("a type");
    procedures
        .create_procedure(
            "patient-1".into(),
            None,
            visit.id,
            NaiveDate::from_ymd_opt(2026, 2, 10).expect("a date"),
            25_000,
            PaymentMethod::None,
            None,
            None,
            None,
            ProcedureStatus::Created,
        )
        .await
        .expect("a procedure");

    let metrics = procedures
        .read_yearly_metrics(&types)
        .await
        .expect("the figures");

    let care = metrics
        .categories
        .iter()
        .position(|c| c.as_deref() == Some("Care"))
        .expect("the category is a column");
    let procedures = &metrics.years[0].procedures;
    assert_eq!(procedures.procedure_count, 1);
    let february = &procedures.months[1];
    assert_eq!((metrics.years[0].year, february.procedure_count), (2026, 1));
    assert_eq!(february.amounts[care], 25_000);
}
