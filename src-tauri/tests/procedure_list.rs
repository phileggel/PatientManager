//! #427 — the procedure list and its statistics, as their commands read them, on an
//! in-memory SQLite database.

#[path = "common/bank.rs"]
mod bank;
use bank::{bank_entries, bank_links};

use std::sync::Arc;

use patient_manager_app::{
    context::{
        fund::SqliteFundRepository,
        patient::{PatientService, SqlitePatientRepository},
        procedure::{
            ProcedureService, ProcedureStatistics, SqliteProcedureRefundRepository,
            SqliteProcedureRepository, SqliteProcedureTypeRepository,
        },
    },
    shared::{event_bus::EventBus, uow::SqlxTransactionManager},
    use_cases::procedure_orchestration::ProcedureOrchestrationService,
};
use sqlx::sqlite::SqlitePoolOptions;
use sqlx::SqlitePool;

async fn setup() -> (ProcedureOrchestrationService, SqlitePool) {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect(":memory:")
        .await
        .expect("in-memory SQLite pool");
    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .expect("migrations");
    for statement in [
        "INSERT INTO patient (id, is_anonymous) VALUES ('patient-1', 0), ('patient-2', 0)",
        "INSERT INTO procedure_type (id, name, default_amount) VALUES ('type-1', 'Séance', 45000)",
    ] {
        sqlx::query(statement).execute(&pool).await.expect("seed");
    }
    let bus = Arc::new(EventBus::new());
    let patients = Arc::new(SqlitePatientRepository::new(pool.clone()));
    let service = ProcedureOrchestrationService {
        context_procedure_service: Arc::new(ProcedureService::new(
            Arc::new(SqliteProcedureRepository::new(pool.clone())),
            bus.clone(),
        )),
        patient_repository: patients.clone(),
        procedure_type_repository: Arc::new(SqliteProcedureTypeRepository::new(pool.clone())),
        fund_repository: Arc::new(SqliteFundRepository::new(pool.clone())),
        procedure_refund_repository: Arc::new(SqliteProcedureRefundRepository::new(pool.clone())),
        patient_service: Arc::new(PatientService::new(patients, bus.clone())),
        bank_entries: bank_entries(&pool, &bus),
        bank_links: bank_links(&pool),
        tracking: Arc::new(SqlxTransactionManager::new(pool.clone())),
    };
    (service, pool)
}

/// A procedure billed 45,00 €, with `paid` received.
async fn seed(
    pool: &SqlitePool,
    id: &str,
    patient: &str,
    date: &str,
    status: &str,
    paid: Option<i64>,
) {
    sqlx::query(
        r#"INSERT INTO "procedure" (id, patient_id, procedure_type_id, procedure_date, billed_amount, paid_amount, payment_status)
           VALUES (?, ?, 'type-1', ?, 45000, ?, ?)"#,
    )
    .bind(id)
    .bind(patient)
    .bind(date)
    .bind(paid)
    .bind(status)
    .execute(pool)
    .await
    .expect("seed the procedure");
}

#[tokio::test]
async fn pro_170_310_the_list_is_by_date_and_marks_the_overdue_procedures() {
    let (service, pool) = setup().await;
    seed(
        &pool,
        "paid",
        "patient-1",
        "2026-02-10",
        "FUND_PAYED",
        Some(45_000),
    )
    .await;
    seed(&pool, "late", "patient-1", "2026-01-10", "CREATED", None).await;
    seed(&pool, "recent", "patient-2", "2026-03-10", "CREATED", None).await;
    seed(&pool, "a-later", "patient-2", "2026-03-10", "CREATED", None).await;

    let lines = service.list_procedures().await.expect("the list");

    let read: Vec<(&str, bool)> = lines
        .iter()
        .map(|line| (line.procedure.id.as_str(), line.is_overdue))
        .collect();
    // "a-later", recorded after "recent" on the same day, stays after it.
    assert_eq!(
        read,
        [
            ("late", true),
            ("paid", false),
            ("recent", false),
            ("a-later", false)
        ]
    );
}

#[tokio::test]
async fn pro_060_the_statistics_count_only_the_procedures_asked_for() {
    let (service, pool) = setup().await;
    seed(
        &pool,
        "paid",
        "patient-1",
        "2026-02-10",
        "FUND_PAYED",
        Some(45_000),
    )
    .await;
    seed(&pool, "open", "patient-1", "2026-02-11", "CREATED", None).await;
    seed(
        &pool,
        "not-shown",
        "patient-2",
        "2026-03-10",
        "CREATED",
        None,
    )
    .await;

    let asked = ["paid", "open", "open", "unknown"]
        .map(String::from)
        .to_vec();
    let statistics = service
        .read_procedure_statistics(asked)
        .await
        .expect("the statistics");

    assert_eq!(
        statistics,
        ProcedureStatistics {
            patient_count: 1,
            procedure_count: 2,
            billed_total: 90_000,
            received_total: 45_000,
            awaited_total: 45_000,
        }
    );
}

/// SQLite takes 32 766 parameters at most in one query.
#[tokio::test]
async fn pro_060_the_statistics_take_more_procedures_than_a_query_takes_parameters() {
    let (service, pool) = setup().await;
    sqlx::query(
        r#"WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 32767)
           INSERT INTO "procedure" (id, patient_id, procedure_type_id, procedure_date, billed_amount, payment_status)
           SELECT 'procedure-' || i, 'patient-1', 'type-1', '2026-03-04', 1000, 'CREATED' FROM n"#,
    )
    .execute(&pool)
    .await
    .expect("seed the procedures");
    let ids = (1..=32_767).map(|i| format!("procedure-{i}")).collect();

    let statistics = service
        .read_procedure_statistics(ids)
        .await
        .expect("statistics of every procedure");

    assert_eq!(statistics.procedure_count, 32_767);
    assert_eq!(statistics.billed_total, 32_767_000);
}
