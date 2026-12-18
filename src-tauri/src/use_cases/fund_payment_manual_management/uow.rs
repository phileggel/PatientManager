//! Unit of work for the manual writes of a fund payment group (ADR-003, #548).
//!
//! Creating, editing and deleting a group write the fund context (the group and
//! its lines) and the procedure context (the procedures it reconciles or
//! releases). All of it happens, or none.

use crate::context::fund::FundPaymentGroup;
use crate::context::procedure::Procedure;
use crate::shared::uow::UnitOfWorkFuture;

/// The writes of a manual group change, on one transaction.
#[async_trait::async_trait]
pub trait ManualFundPaymentUnitOfWork: Send {
    /// The group with its lines.
    async fn create_group(&mut self, group: &FundPaymentGroup) -> anyhow::Result<()>;
    /// The group's date and total, its lines replaced by the group's.
    async fn update_group(&mut self, group: &FundPaymentGroup) -> anyhow::Result<()>;
    /// The group and its lines.
    async fn delete_group(&mut self, group_id: &str) -> anyhow::Result<()>;
    /// The procedures the group takes or lets go.
    async fn update_procedures(&mut self, procedures: &[Procedure]) -> anyhow::Result<()>;
}

/// What the orchestrator asks to run atomically.
pub type ManualFundPaymentOperation =
    Box<dyn for<'a> FnOnce(&'a mut dyn ManualFundPaymentUnitOfWork) -> UnitOfWorkFuture<'a> + Send>;

/// Runs an operation in one transaction: committed when it returns `Ok`,
/// rolled back when it returns `Err`.
#[async_trait::async_trait]
pub trait ManualFundPaymentTransactionManager: Send + Sync {
    async fn run(&self, operation: ManualFundPaymentOperation) -> anyhow::Result<()>;
}
