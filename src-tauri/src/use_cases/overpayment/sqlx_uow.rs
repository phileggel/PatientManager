//! The unit of work of an overpayment refund over SQLite: the repositories' row
//! writers on one transaction of the shared `SqlxTransactionManager` (ADR-003).

use anyhow::Context;

use crate::context::bank::{BankEntry, SqliteBankEntryLinkRepository, SqliteBankEntryRepository};
use crate::context::fund::{FundPaymentGroup, SqliteFundPaymentRepository};
use crate::context::procedure::{
    Procedure, ProcedureRefund, SqliteProcedureRefundRepository, SqliteProcedureRepository,
};
use crate::shared::uow::SqlxTransactionManager;

use super::uow::{OverpaymentOperation, OverpaymentTransactionManager, OverpaymentUnitOfWork};

struct SqlxOverpaymentUnitOfWork {
    tx: sqlx::Transaction<'static, sqlx::Sqlite>,
}

#[async_trait::async_trait]
impl OverpaymentUnitOfWork for SqlxOverpaymentUnitOfWork {
    async fn insert_procedure(&mut self, procedure: &Procedure) -> anyhow::Result<()> {
        SqliteProcedureRepository::insert_in(&mut self.tx, procedure).await
    }

    async fn update_procedure(&mut self, procedure: &Procedure) -> anyhow::Result<()> {
        SqliteProcedureRepository::update_in(&mut self.tx, procedure).await
    }

    async fn delete_procedure(&mut self, procedure_id: &str) -> anyhow::Result<bool> {
        SqliteProcedureRepository::delete_in(&mut self.tx, procedure_id).await
    }

    async fn insert_group(&mut self, group: &FundPaymentGroup) -> anyhow::Result<()> {
        SqliteFundPaymentRepository::insert_group_in(&mut self.tx, group).await
    }

    async fn delete_group(&mut self, group_id: &str) -> anyhow::Result<()> {
        SqliteFundPaymentRepository::delete_lines_in(&mut self.tx, group_id).await?;
        SqliteFundPaymentRepository::delete_group_in(&mut self.tx, group_id).await
    }

    async fn insert_entry(&mut self, entry: &BankEntry, group_id: &str) -> anyhow::Result<()> {
        SqliteBankEntryRepository::insert_in(&mut self.tx, entry).await?;
        SqliteBankEntryLinkRepository::link_fund_groups_in(
            &mut self.tx,
            &entry.id,
            &[group_id.to_string()],
        )
        .await
    }

    async fn delete_entry(&mut self, entry_id: &str) -> anyhow::Result<()> {
        SqliteBankEntryLinkRepository::unlink_all_fund_groups_in(&mut self.tx, entry_id).await?;
        SqliteBankEntryRepository::delete_in(&mut self.tx, entry_id).await
    }

    async fn insert_refund(&mut self, refund: &ProcedureRefund) -> anyhow::Result<()> {
        SqliteProcedureRefundRepository::insert_in(&mut self.tx, refund).await
    }

    async fn delete_refund(&mut self, refund_id: &str) -> anyhow::Result<()> {
        SqliteProcedureRefundRepository::delete_in(&mut self.tx, refund_id).await
    }
}

#[async_trait::async_trait]
impl OverpaymentTransactionManager for SqlxTransactionManager {
    async fn run(&self, operation: OverpaymentOperation) -> anyhow::Result<()> {
        let tx = self.begin().await?;
        let mut uow = SqlxOverpaymentUnitOfWork { tx };
        // An `Err` returns here: dropping the transaction rolls it back.
        operation(&mut uow).await?;
        uow.tx
            .commit()
            .await
            .context("Failed to commit the overpayment refund")?;
        Ok(())
    }
}
