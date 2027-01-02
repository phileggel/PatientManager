//! The bank context's side of a procedure's own cash payment, on the test's database.

use std::sync::Arc;

use patient_manager_app::{
    context::bank::{
        BankEntryService, SqliteBankAccountRepository, SqliteBankEntryLinkRepository,
        SqliteBankEntryRepository,
    },
    shared::event_bus::EventBus,
};
use sqlx::SqlitePool;

pub fn bank_entries(pool: &SqlitePool, bus: &Arc<EventBus>) -> Arc<BankEntryService> {
    Arc::new(BankEntryService::new(
        Arc::new(SqliteBankEntryRepository::new(pool.clone())),
        Arc::new(SqliteBankAccountRepository::new(pool.clone())),
        bus.clone(),
    ))
}

pub fn bank_links(pool: &SqlitePool) -> Arc<SqliteBankEntryLinkRepository> {
    Arc::new(SqliteBankEntryLinkRepository::new(pool.clone()))
}
