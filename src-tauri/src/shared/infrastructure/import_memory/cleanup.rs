//! The start's removal of what the imports remember about an object that is gone.

use sqlx::SqlitePool;

use crate::shared::logger::BACKEND;

use super::{SqliteBankFundLabelMappingRepository, SqliteExcelAmountMappingRepository};

/// EXI-251, BAS-041E — removes the amounts whose procedure type is gone and the labels whose
/// fund is gone. A removal that fails is logged and stops neither the other nor the start:
/// the next start tries again (EXI-251A, BAS-041F).
pub async fn forget_what_names_nothing(pool: &SqlitePool) {
    let amounts = SqliteExcelAmountMappingRepository::new(pool.clone());
    log_removal("amounts of deleted types", amounts.delete_orphans().await);
    let labels = SqliteBankFundLabelMappingRepository::new(pool.clone());
    log_removal("labels of deleted funds", labels.delete_orphans().await);
}

fn log_removal(what: &'static str, removal: anyhow::Result<u64>) {
    match removal {
        Ok(removed) => tracing::info!(target: BACKEND, what, removed, "Import memory cleaned"),
        Err(e) => tracing::error!(target: BACKEND, what, err = ?e, "Import memory not cleaned"),
    }
}

#[cfg(test)]
#[path = "cleanup_tests.rs"]
mod tests;
