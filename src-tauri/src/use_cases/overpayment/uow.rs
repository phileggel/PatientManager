//! The unit of work of an overpayment refund (ADR-003): recording one writes the
//! refund procedure, its fund payment, its bank entry, their link, the refund
//! record and the source's status together or not at all (REF-050); cancelling
//! it undoes them the same way (REF-210).
//!
//! The orchestrator loads and decides outside the unit of work, and notifies
//! through the owning services once it has committed.

use crate::context::bank::BankEntry;
use crate::context::fund::FundPaymentGroup;
use crate::context::procedure::{Procedure, ProcedureRefund};
use crate::shared::uow::UnitOfWorkFuture;

/// Everything recording a refund writes, decided before any write.
pub(super) struct RefundCreation {
    pub refund_procedure: Procedure,
    pub group: FundPaymentGroup,
    pub entry: BankEntry,
    pub refund: ProcedureRefund,
    /// The source, `Overpaid` (REF-160).
    pub source: Procedure,
}

/// What a cancellation writes: the source with its status back, and the refund
/// whose records go.
pub(super) struct RefundRemoval {
    pub source: Procedure,
    pub refund: ProcedureRefund,
}

/// The writes of a refund and of its cancellation, on one transaction.
#[async_trait::async_trait]
pub trait OverpaymentUnitOfWork: Send {
    async fn insert_procedure(&mut self, procedure: &Procedure) -> anyhow::Result<()>;
    async fn update_procedure(&mut self, procedure: &Procedure) -> anyhow::Result<()>;
    /// False when a record still refers to it, or no row matched.
    async fn delete_procedure(&mut self, procedure_id: &str) -> anyhow::Result<bool>;
    async fn insert_group(&mut self, group: &FundPaymentGroup) -> anyhow::Result<()>;
    /// The group and its lines.
    async fn delete_group(&mut self, group_id: &str) -> anyhow::Result<()>;
    /// The bank entry and its link to the group.
    async fn insert_entry(&mut self, entry: &BankEntry, group_id: &str) -> anyhow::Result<()>;
    /// The bank entry and its link to the group.
    async fn delete_entry(&mut self, entry_id: &str) -> anyhow::Result<()>;
    async fn insert_refund(&mut self, refund: &ProcedureRefund) -> anyhow::Result<()>;
    async fn delete_refund(&mut self, refund_id: &str) -> anyhow::Result<()>;
}

/// What the orchestrator asks to run atomically.
pub type OverpaymentOperation =
    Box<dyn for<'a> FnOnce(&'a mut dyn OverpaymentUnitOfWork) -> UnitOfWorkFuture<'a> + Send>;

/// Runs an operation in one transaction: committed when it returns `Ok`,
/// rolled back when it returns `Err`.
#[async_trait::async_trait]
pub trait OverpaymentTransactionManager: Send + Sync {
    async fn run(&self, operation: OverpaymentOperation) -> anyhow::Result<()>;
}

/// REF-050 — record a refund in one transaction.
pub(super) async fn record_refund(
    manager: &dyn OverpaymentTransactionManager,
    creation: RefundCreation,
) -> anyhow::Result<()> {
    manager
        .run(Box::new(move |uow| {
            Box::pin(async move {
                uow.insert_procedure(&creation.refund_procedure).await?;
                uow.insert_group(&creation.group).await?;
                uow.insert_entry(&creation.entry, &creation.group.id)
                    .await?;
                uow.insert_refund(&creation.refund).await?;
                uow.update_procedure(&creation.source).await
            })
        }))
        .await
}

/// REF-210 — remove a refund and give its source its status back, in one
/// transaction.
pub(super) async fn remove_refund(
    manager: &dyn OverpaymentTransactionManager,
    removal: RefundRemoval,
) -> anyhow::Result<()> {
    manager
        .run(Box::new(move |uow| {
            Box::pin(async move {
                let refund = &removal.refund;
                uow.update_procedure(&removal.source).await?;
                uow.delete_refund(&refund.id).await?;
                uow.delete_entry(&refund.refund_bank_transfer_id).await?;
                uow.delete_group(&refund.refund_fund_payment_group_id)
                    .await?;
                // Its records are gone: whatever still refers to it is not the refund's.
                anyhow::ensure!(
                    uow.delete_procedure(&refund.refund_procedure_id).await?,
                    "refund procedure {} not deleted",
                    refund.refund_procedure_id
                );
                Ok(())
            })
        }))
        .await
}
