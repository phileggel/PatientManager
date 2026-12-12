//! The Excel import unit of work over SQLite: the repositories' row writers on
//! one transaction of the shared `SqlxTransactionManager` (ADR-003).

use anyhow::Context;

use crate::context::fund::{Fund, SqliteFundRepository};
use crate::context::patient::{Patient, SqlitePatientRepository};
use crate::context::procedure::{Procedure, SqliteProcedureRepository};
use crate::shared::uow::SqlxTransactionManager;

use super::uow::{ExcelImportOperation, ExcelImportTransactionManager, ExcelImportUnitOfWork};

struct SqlxExcelImportUnitOfWork {
    tx: sqlx::Transaction<'static, sqlx::Sqlite>,
}

#[async_trait::async_trait]
impl ExcelImportUnitOfWork for SqlxExcelImportUnitOfWork {
    async fn insert_patient(&mut self, patient: &Patient) -> anyhow::Result<()> {
        SqlitePatientRepository::insert_in(&mut self.tx, patient).await
    }

    async fn insert_fund(&mut self, fund: &Fund) -> anyhow::Result<()> {
        SqliteFundRepository::insert_in(&mut self.tx, fund).await
    }

    async fn delete_procedures_of_month(&mut self, month: &str) -> anyhow::Result<u64> {
        SqliteProcedureRepository::delete_by_month_in(&mut self.tx, month).await
    }

    async fn insert_procedure(&mut self, procedure: &Procedure) -> anyhow::Result<()> {
        SqliteProcedureRepository::insert_in(&mut self.tx, procedure).await
    }

    async fn update_patient(&mut self, patient: &Patient) -> anyhow::Result<()> {
        SqlitePatientRepository::update_in(&mut self.tx, patient).await
    }
}

#[async_trait::async_trait]
impl ExcelImportTransactionManager for SqlxTransactionManager {
    async fn run(&self, operation: ExcelImportOperation) -> anyhow::Result<()> {
        let tx = self.begin().await?;
        let mut uow = SqlxExcelImportUnitOfWork { tx };
        // An `Err` returns here: dropping the transaction rolls it back.
        operation(&mut uow).await?;
        uow.tx
            .commit()
            .await
            .context("Failed to commit the Excel import")?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "sqlx_uow_tests.rs"]
mod tests;
