//! The manual fund payment unit of work over SQLite: the repositories' row
//! writers on one transaction of the shared `SqlxTransactionManager` (ADR-003).

use anyhow::Context;

use crate::context::fund::{FundPaymentGroup, SqliteFundPaymentRepository};
use crate::context::procedure::{Procedure, SqliteProcedureRepository};
use crate::shared::uow::SqlxTransactionManager;

use super::uow::{
    ManualFundPaymentOperation, ManualFundPaymentTransactionManager, ManualFundPaymentUnitOfWork,
};

struct SqlxManualFundPaymentUnitOfWork {
    tx: sqlx::Transaction<'static, sqlx::Sqlite>,
}

#[async_trait::async_trait]
impl ManualFundPaymentUnitOfWork for SqlxManualFundPaymentUnitOfWork {
    async fn create_group(&mut self, group: &FundPaymentGroup) -> anyhow::Result<()> {
        SqliteFundPaymentRepository::insert_group_in(&mut self.tx, group).await
    }

    async fn update_group(&mut self, group: &FundPaymentGroup) -> anyhow::Result<()> {
        SqliteFundPaymentRepository::update_group_in(&mut self.tx, group).await
    }

    async fn delete_group(&mut self, group_id: &str) -> anyhow::Result<()> {
        SqliteFundPaymentRepository::delete_lines_in(&mut self.tx, group_id).await?;
        SqliteFundPaymentRepository::delete_group_in(&mut self.tx, group_id).await
    }

    async fn update_procedures(&mut self, procedures: &[Procedure]) -> anyhow::Result<()> {
        for procedure in procedures {
            SqliteProcedureRepository::update_in(&mut self.tx, procedure).await?;
        }
        Ok(())
    }
}

#[async_trait::async_trait]
impl ManualFundPaymentTransactionManager for SqlxTransactionManager {
    async fn run(&self, operation: ManualFundPaymentOperation) -> anyhow::Result<()> {
        let tx = self.begin().await?;
        let mut uow = SqlxManualFundPaymentUnitOfWork { tx };
        // An `Err` returns here: dropping the transaction rolls it back.
        operation(&mut uow).await?;
        uow.tx
            .commit()
            .await
            .context("Failed to commit the manual fund payment change")
    }
}
