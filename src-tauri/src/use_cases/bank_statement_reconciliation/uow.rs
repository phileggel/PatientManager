//! Unit of work of a statement's validation (ADR-003, BAS-074).
//!
//! A validate writes several aggregates: labels, groups, bank entries and their links,
//! procedures. They are recorded together or not at all.
//!
//! Declared per use case (B18: a use case imports no other use case). The orchestrator
//! loads and decides outside the unit of work, then hands the writes to
//! [`StatementValidationTransactionManager::run`] and notifies once it has committed.

use crate::context::bank::BankEntry;
use crate::context::fund::{FundPaymentGroup, FundPaymentGroupStatus};
use crate::context::procedure::Procedure;
use crate::shared::uow::UnitOfWorkFuture;

use super::validation::{LabelAssignment, StatementValidation};

/// The writes a validation makes, on one transaction.
#[async_trait::async_trait]
pub trait StatementValidationUnitOfWork: Send {
    async fn save_label(
        &mut self,
        bank_account_id: &str,
        label: &LabelAssignment,
    ) -> anyhow::Result<()>;

    async fn insert_group(&mut self, group: &FundPaymentGroup) -> anyhow::Result<()>;

    async fn insert_entry(&mut self, entry: &BankEntry) -> anyhow::Result<()>;

    /// Refused with `GroupNotEligible` when another entry settles the group (BAS-053C).
    async fn link_group(&mut self, entry_id: &str, group_id: &str) -> anyhow::Result<()>;

    async fn update_procedures(&mut self, procedures: Vec<Procedure>) -> anyhow::Result<()>;

    async fn update_group_status(
        &mut self,
        group_id: &str,
        status: FundPaymentGroupStatus,
    ) -> anyhow::Result<()>;
}

/// What a use case asks to run atomically.
pub type StatementValidationOperation = Box<
    dyn for<'a> FnOnce(&'a mut dyn StatementValidationUnitOfWork) -> UnitOfWorkFuture<'a> + Send,
>;

/// Runs an operation in one transaction: committed when it returns `Ok`,
/// rolled back when it returns `Err`.
#[async_trait::async_trait]
pub trait StatementValidationTransactionManager: Send + Sync {
    async fn run(&self, operation: StatementValidationOperation) -> anyhow::Result<()>;
}

/// BAS-074 — record a whole validation in one transaction.
pub(super) async fn record(
    manager: &dyn StatementValidationTransactionManager,
    validation: StatementValidation,
) -> anyhow::Result<()> {
    manager
        .run(Box::new(move |uow| {
            Box::pin(async move {
                for label in &validation.labels {
                    uow.save_label(&validation.bank_account_id, label).await?;
                }
                for group in &validation.born_groups {
                    uow.insert_group(group).await?;
                }
                for settlement in validation.settlements {
                    uow.insert_entry(&settlement.entry).await?;
                    uow.link_group(&settlement.entry.id, &settlement.group_id)
                        .await?;
                    uow.update_procedures(settlement.procedures).await?;
                    uow.update_group_status(&settlement.group_id, settlement.status)
                        .await?;
                }
                Ok(())
            })
        }))
        .await
}

/// What a [`RecordingValidation`] was given to write.
#[cfg(test)]
#[derive(Debug, Default, Clone)]
pub struct Recorded {
    pub labels: Vec<LabelAssignment>,
    pub groups: Vec<FundPaymentGroup>,
    pub entries: Vec<BankEntry>,
    pub links: Vec<(String, String)>,
    pub procedures: Vec<Procedure>,
    pub statuses: Vec<(String, FundPaymentGroupStatus)>,
}

/// Test double for the orchestrator's tests: it keeps what it is given, or fails. Not
/// atomic — atomicity is proven against SQLite in `tests/bank_statement_reconciliation_crud.rs`.
#[cfg(test)]
#[derive(Debug, Default, Clone)]
pub struct RecordingValidation {
    pub recorded: std::sync::Arc<std::sync::Mutex<Recorded>>,
    pub fails: bool,
}

#[cfg(test)]
impl RecordingValidation {
    pub fn recorded(&self) -> Recorded {
        self.recorded.lock().expect("lock").clone()
    }

    fn record(&self, write: impl FnOnce(&mut Recorded)) -> anyhow::Result<()> {
        anyhow::ensure!(!self.fails, "disk full");
        write(&mut self.recorded.lock().expect("lock"));
        Ok(())
    }
}

#[cfg(test)]
#[async_trait::async_trait]
impl StatementValidationUnitOfWork for RecordingValidation {
    async fn save_label(&mut self, _: &str, label: &LabelAssignment) -> anyhow::Result<()> {
        self.record(|r| r.labels.push(label.clone()))
    }

    async fn insert_group(&mut self, group: &FundPaymentGroup) -> anyhow::Result<()> {
        self.record(|r| r.groups.push(group.clone()))
    }

    async fn insert_entry(&mut self, entry: &BankEntry) -> anyhow::Result<()> {
        self.record(|r| r.entries.push(entry.clone()))
    }

    async fn link_group(&mut self, entry_id: &str, group_id: &str) -> anyhow::Result<()> {
        self.record(|r| r.links.push((entry_id.to_string(), group_id.to_string())))
    }

    async fn update_procedures(&mut self, procedures: Vec<Procedure>) -> anyhow::Result<()> {
        self.record(|r| r.procedures.extend(procedures))
    }

    async fn update_group_status(
        &mut self,
        group_id: &str,
        status: FundPaymentGroupStatus,
    ) -> anyhow::Result<()> {
        self.record(|r| r.statuses.push((group_id.to_string(), status)))
    }
}

#[cfg(test)]
#[async_trait::async_trait]
impl StatementValidationTransactionManager for RecordingValidation {
    async fn run(&self, operation: StatementValidationOperation) -> anyhow::Result<()> {
        operation(&mut self.clone()).await
    }
}
