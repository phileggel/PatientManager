//! The validation's unit of work over SQLite: the repositories' row writers on one
//! transaction of the shared `SqlxTransactionManager`.

use anyhow::Context;

use crate::context::bank::{BankEntry, SqliteBankEntryLinkRepository, SqliteBankEntryRepository};
use crate::context::fund::{FundPaymentGroup, FundPaymentGroupStatus, SqliteFundPaymentRepository};
use crate::context::procedure::{Procedure, SqliteProcedureRepository};
use crate::shared::import_memory::SqliteBankFundLabelMappingRepository;
use crate::shared::logger::BACKEND;
use crate::shared::uow::SqlxTransactionManager;

use super::error::BankStatementReconciliationTask;
use super::uow::{
    StatementValidationOperation, StatementValidationTransactionManager,
    StatementValidationUnitOfWork,
};
use super::validation::LabelAssignment;

struct SqlxStatementValidationUnitOfWork {
    tx: sqlx::Transaction<'static, sqlx::Sqlite>,
}

/// One bank entry at most settles a group (BSM-038): the index on the links refuses a second.
fn is_already_linked(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<sqlx::Error>()
        .and_then(sqlx::Error::as_database_error)
        .is_some_and(|e| e.is_unique_violation())
}

#[async_trait::async_trait]
impl StatementValidationUnitOfWork for SqlxStatementValidationUnitOfWork {
    async fn save_label(
        &mut self,
        bank_account_id: &str,
        label: &LabelAssignment,
    ) -> anyhow::Result<()> {
        SqliteBankFundLabelMappingRepository::save_in(
            &mut self.tx,
            bank_account_id,
            &label.bank_label,
            label.fund_id.as_deref(),
        )
        .await
    }

    async fn insert_group(&mut self, group: &FundPaymentGroup) -> anyhow::Result<()> {
        SqliteFundPaymentRepository::insert_group_in(&mut self.tx, group).await
    }

    async fn insert_entry(&mut self, entry: &BankEntry) -> anyhow::Result<()> {
        SqliteBankEntryRepository::insert_in(&mut self.tx, entry).await
    }

    async fn link_group(&mut self, entry_id: &str, group_id: &str) -> anyhow::Result<()> {
        let group_ids = [group_id.to_string()];
        SqliteBankEntryLinkRepository::link_fund_groups_in(&mut self.tx, entry_id, &group_ids)
            .await
            .map_err(|e| {
                if !is_already_linked(&e) {
                    return e;
                }
                tracing::warn!(target: BACKEND, group_id = %group_id, "Validate refused: another bank entry settles the group");
                BankStatementReconciliationTask::GroupNotEligible.into()
            })
    }

    async fn update_procedures(&mut self, procedures: Vec<Procedure>) -> anyhow::Result<()> {
        for procedure in &procedures {
            SqliteProcedureRepository::update_in(&mut self.tx, procedure).await?;
        }
        Ok(())
    }

    async fn update_group_status(
        &mut self,
        group_id: &str,
        status: FundPaymentGroupStatus,
    ) -> anyhow::Result<()> {
        SqliteFundPaymentRepository::update_group_status_in(&mut self.tx, group_id, status).await
    }
}

#[async_trait::async_trait]
impl StatementValidationTransactionManager for SqlxTransactionManager {
    async fn run(&self, operation: StatementValidationOperation) -> anyhow::Result<()> {
        let tx = self.begin().await?;
        let mut uow = SqlxStatementValidationUnitOfWork { tx };
        // An `Err` returns here: dropping the transaction rolls it back.
        operation(&mut uow).await?;
        uow.tx
            .commit()
            .await
            .context("Failed to commit the statement's validation")?;
        Ok(())
    }
}
