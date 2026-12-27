//! What the tests of the repository's files share.

use chrono::NaiveDate;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

use super::procedure::SqliteProcedureRepository;
use crate::context::procedure::domain::{
    PaymentMethod, Procedure, ProcedureRepository, ProcedureStatus,
};
pub(super) async fn setup() -> SqliteProcedureRepository {
    let opts = SqliteConnectOptions::new()
        .in_memory(true)
        .foreign_keys(false);
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(opts)
        .await
        .unwrap();
    sqlx::migrate!("./migrations").run(&pool).await.unwrap();
    SqliteProcedureRepository::new(pool)
}

/// Parse an ISO `YYYY-MM-DD` literal into `NaiveDate`. Test-only helper to keep
/// inline fixtures readable now that the repo trait takes `NaiveDate`.
pub(super) fn d(s: &str) -> NaiveDate {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
}

/// A `Created` procedure of `date`, billed 100,00 €, stored.
pub(super) async fn created(repo: &SqliteProcedureRepository, date: &str) -> Procedure {
    repo.create_procedure(
        "patient-1".into(),
        None,
        "t1".into(),
        d(date),
        100_000,
        PaymentMethod::None,
        None,
        None,
        None,
        ProcedureStatus::Created,
    )
    .await
    .unwrap()
}

/// `created`, then written off and stored.
pub(super) async fn written_off(repo: &SqliteProcedureRepository, date: &str) -> Procedure {
    let written_off = created(repo, date)
        .await
        .write_off(d("2026-12-12"))
        .unwrap();
    let updated = repo.update_write_off(&written_off).await.unwrap();
    assert!(updated);
    written_off
}
