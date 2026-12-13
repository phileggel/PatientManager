use std::sync::Arc;

use chrono::Local;

use crate::context::bank::{
    BankAccount, BankAccountService, BankEntry, BankEntryLinkRepository, BankEntryService,
    BankEntryType, BankError,
};
use crate::context::fund::{FundPaymentGroup, FundPaymentService};
use crate::context::procedure::{
    PaymentMethod, Procedure, ProcedureRefund, ProcedureRefundRepository, ProcedureService,
};
use crate::shared::logger::BACKEND;

use super::domain::{CreateOverpaymentRequest, ProcedureRefundInfo, ReadRefund, RefundSource};
use super::error::{OverpaymentError, OverpaymentTask};
use super::uow::{
    record_refund, remove_refund, OverpaymentTransactionManager, RefundCreation, RefundRemoval,
};

/// Orchestrator for the overpayment refund feature (REF).
/// Cross-context: coordinates Procedure, Fund, and Bank bounded contexts.
pub struct OverpaymentOrchestrator {
    pub(super) procedure_service: Arc<ProcedureService>,
    pub(super) fund_payment_service: Arc<FundPaymentService>,
    bank_transfer_service: Arc<BankEntryService>,
    bank_account_service: Arc<BankAccountService>,
    transfer_link_repo: Arc<dyn BankEntryLinkRepository>,
    pub(super) procedure_refund_repo: Arc<dyn ProcedureRefundRepository>,
    pub(super) transactions: Arc<dyn OverpaymentTransactionManager>,
}

impl OverpaymentOrchestrator {
    pub fn new(
        procedure_service: Arc<ProcedureService>,
        fund_payment_service: Arc<FundPaymentService>,
        bank_transfer_service: Arc<BankEntryService>,
        bank_account_service: Arc<BankAccountService>,
        transfer_link_repo: Arc<dyn BankEntryLinkRepository>,
        procedure_refund_repo: Arc<dyn ProcedureRefundRepository>,
        transactions: Arc<dyn OverpaymentTransactionManager>,
    ) -> Self {
        Self {
            procedure_service,
            fund_payment_service,
            bank_transfer_service,
            bank_account_service,
            transfer_link_repo,
            procedure_refund_repo,
            transactions,
        }
    }

    /// REF-046 — reads a refund as `create_overpayment` would and writes
    /// nothing: every REF-045 refusal at once, or accepted. Eligibility and the
    /// account's existence are judged by recording (REF-010, REF-011, REF-070).
    pub async fn check_overpayment(
        &self,
        req: CreateOverpaymentRequest,
    ) -> Result<(), OverpaymentError> {
        let source = self
            .procedure_service
            .read_procedure(&req.source_procedure_id)
            .await?
            .ok_or_else(|| OverpaymentTask::SourceProcedureNotFound {
                id: req.source_procedure_id.clone(),
            })?;
        req.read(source.confirmed_payment_date, Local::now().date_naive())?;
        Ok(())
    }

    /// Record a refund: its procedure, fund payment, bank entry, link and refund
    /// record, and the source `Overpaid`, all or nothing (REF-050 to REF-160).
    pub async fn create_overpayment(
        &self,
        req: CreateOverpaymentRequest,
    ) -> Result<(), OverpaymentError> {
        tracing::info!(
            target: BACKEND,
            source_procedure_id = %req.source_procedure_id,
            refund_date = %req.refund_date,
            "Creating overpayment refund"
        );

        // The source, then the form, then the account: every refusal comes before
        // any write.
        let source = self
            .procedure_service
            .read_procedure(&req.source_procedure_id)
            .await?
            .ok_or_else(|| OverpaymentTask::SourceProcedureNotFound {
                id: req.source_procedure_id.clone(),
            })?;
        if !source.is_refundable() {
            return Err(OverpaymentTask::SourceNotRefundable.into());
        }
        let fund_id = source
            .fund_id
            .clone()
            .ok_or_else(|| OverpaymentTask::SourceHasNoFund {
                id: source.id.clone(),
            })?;
        let read = req.read(source.confirmed_payment_date, Local::now().date_naive())?;
        let bank_account = self.refund_account(&req.bank_account_id).await?;

        let creation = build_refund(source, fund_id, read, bank_account, req.reason)?;
        let refund_procedure_id = creation.refund_procedure.id.clone();
        record_refund(self.transactions.as_ref(), creation)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "create_overpayment: nothing written");
                OverpaymentTask::DatabaseError
            })?;
        self.notify_refund_changed();

        tracing::info!(
            target: BACKEND,
            source_procedure_id = %req.source_procedure_id,
            refund_procedure_id = %refund_procedure_id,
            "Overpayment refund created successfully"
        );
        Ok(())
    }

    /// REF-070 — the account the refund leaves from, one of the user's.
    async fn refund_account(&self, account_id: &str) -> Result<BankAccount, OverpaymentError> {
        self.bank_account_service
            .read_account(account_id)
            .await
            .map_err(|e| match e {
                BankError::BankAccountNotFound { .. } => OverpaymentTask::BankAccountNotFound {
                    id: account_id.to_string(),
                }
                .into(),
                _ => {
                    tracing::error!(target: BACKEND, err = ?e, "REF-070: bank account service failed");
                    OverpaymentTask::DatabaseError.into()
                }
            })
    }

    /// The owning services tell their listeners, once the writes are committed
    /// (ADR-003).
    fn notify_refund_changed(&self) {
        self.procedure_service.notify_procedures_updated();
        self.fund_payment_service.notify_group_updated();
        self.bank_transfer_service.notify_transfers_updated();
    }

    /// Cancel an overpayment refund, reversing the full creation cascade, all or
    /// nothing (REF-210), or the link alone when it is linked (REF-256).
    /// Always receives `source_procedure_id` as identifier.
    pub async fn cancel_overpayment(
        &self,
        source_procedure_id: &str,
    ) -> Result<(), OverpaymentError> {
        tracing::info!(
            target: BACKEND,
            source_procedure_id = %source_procedure_id,
            "Cancelling overpayment refund"
        );

        let refund = self
            .procedure_refund_repo
            .find_by_source_procedure_id(source_procedure_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e,"DB error finding refund record by source");
                OverpaymentTask::DatabaseError
            })?
            .ok_or(OverpaymentTask::RefundRecordNotFound)?;
        let source = self.source_once_cancelled(&refund).await?;
        if refund.is_linked() {
            return self.cancel_linked_refund(source, refund).await;
        }

        remove_refund(self.transactions.as_ref(), RefundRemoval { source, refund })
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "cancel_overpayment: nothing written");
                OverpaymentTask::DatabaseError
            })?;
        self.notify_refund_changed();

        tracing::info!(
            target: BACKEND,
            source_procedure_id = %source_procedure_id,
            "Overpayment refund cancelled successfully"
        );
        Ok(())
    }

    /// REF-259 — the source of a refund as its cancellation gives it back.
    pub(super) async fn source_once_cancelled(
        &self,
        refund: &ProcedureRefund,
    ) -> Result<Procedure, OverpaymentError> {
        let source = self
            .procedure_service
            .read_procedure(&refund.source_procedure_id)
            .await?
            .ok_or_else(|| OverpaymentTask::SourceProcedureNotFound {
                id: refund.source_procedure_id.clone(),
            })?
            .undo_overpaid(refund);
        self.follow_its_wire(source).await
    }

    /// REF-259 — the source as its wire leaves it now: the wire of its payment may
    /// have been deleted, edited or recorded again while it was `Overpaid`. An
    /// imported source has neither.
    async fn follow_its_wire(&self, source: Procedure) -> Result<Procedure, OverpaymentError> {
        let Some(group_id) = self.group_of(&source.id).await? else {
            return Ok(source);
        };
        let unpaid = source.revert_fund_payment();
        match self.wire_of_group(&group_id).await? {
            Some(wire) => Ok(unpaid.settle_by_fund_group(wire.transfer_date)?),
            None => Ok(unpaid),
        }
    }

    /// The fund payment that holds the procedure, if any.
    pub(super) async fn group_of(
        &self,
        procedure_id: &str,
    ) -> Result<Option<String>, OverpaymentError> {
        Ok(self
            .fund_payment_service
            .find_group_id_by_procedure(procedure_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "DB error finding the source's group");
                OverpaymentTask::DatabaseError
            })?)
    }

    /// The bank entry that settles the fund payment, if any.
    async fn wire_of_group(&self, group_id: &str) -> Result<Option<BankEntry>, OverpaymentError> {
        let Some(entry_id) = self
            .transfer_link_repo
            .get_transfer_for_fund_group(group_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "DB error finding the source's transfer");
                OverpaymentTask::DatabaseError
            })?
        else {
            return Ok(None);
        };
        Ok(self
            .bank_transfer_service
            .read_transfer(&entry_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "DB error reading the source's transfer");
                OverpaymentTask::DatabaseError
            })?)
    }

    /// Fetch a ProcedureRefund by source_procedure_id.
    /// Used by the frontend to resolve source_procedure_id from the OverpaymentRefund modal (REF-200).
    pub async fn get_procedure_refund_by_source(
        &self,
        source_procedure_id: &str,
    ) -> Result<Option<ProcedureRefundInfo>, OverpaymentError> {
        let record = self
            .procedure_refund_repo
            .find_by_source_procedure_id(source_procedure_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e,"DB error finding refund by source procedure");
                OverpaymentTask::DatabaseError
            })?;

        Ok(record.map(|r| ProcedureRefundInfo {
            id: r.id,
            source_procedure_id: r.source_procedure_id,
            refund_procedure_id: r.refund_procedure_id,
            refund_date: r.refund_date.format("%Y-%m-%d").to_string(),
            reason: r.reason,
            previous_payment_status: r.previous_payment_status,
        }))
    }

    /// REF-020, REF-075 — what the refund form shows of its source.
    pub async fn get_refund_source(
        &self,
        source_procedure_id: &str,
    ) -> Result<RefundSource, OverpaymentError> {
        let source = self
            .procedure_service
            .read_procedure(source_procedure_id)
            .await?
            .ok_or_else(|| OverpaymentTask::SourceProcedureNotFound {
                id: source_procedure_id.to_string(),
            })?;
        Ok(RefundSource {
            refund_amount: source.received_amount(),
            bank_account_id: self.get_source_bank_account(source_procedure_id).await?,
        })
    }

    /// REF-075 — the bank account of the source's original bank transfer, when it
    /// resolves to an existing account: procedure → fund group → bank transfer.
    async fn get_source_bank_account(
        &self,
        source_procedure_id: &str,
    ) -> Result<Option<String>, OverpaymentError> {
        let Some(group_id) = self.group_of(source_procedure_id).await? else {
            return Ok(None);
        };
        let Some(transfer) = self.wire_of_group(&group_id).await? else {
            return Ok(None);
        };
        match self
            .bank_account_service
            .read_account(&transfer.bank_account.id)
            .await
        {
            Ok(account) => Ok(Some(account.id)),
            Err(BankError::BankAccountNotFound { .. }) => Ok(None),
            Err(e) => {
                tracing::error!(target: BACKEND, err = ?e, "DB error reading the source's account");
                Err(OverpaymentTask::DatabaseError.into())
            }
        }
    }

    /// Fetch a ProcedureRefund by refund_procedure_id.
    /// Used by the frontend when cancelling from the OverpaymentRefund modal (REF-200):
    /// the modal only has the refund procedure's ID and must resolve source_procedure_id.
    pub async fn get_procedure_refund_by_refund_procedure(
        &self,
        refund_procedure_id: &str,
    ) -> Result<Option<ProcedureRefundInfo>, OverpaymentError> {
        let record = self
            .procedure_refund_repo
            .find_by_refund_procedure_id(refund_procedure_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e,"DB error finding refund by refund procedure");
                OverpaymentTask::DatabaseError
            })?;

        Ok(record.map(|r| ProcedureRefundInfo {
            id: r.id,
            source_procedure_id: r.source_procedure_id,
            refund_procedure_id: r.refund_procedure_id,
            refund_date: r.refund_date.format("%Y-%m-%d").to_string(),
            reason: r.reason,
            previous_payment_status: r.previous_payment_status,
        }))
    }
}

/// Everything recording a refund writes, built before any write.
fn build_refund(
    source: Procedure,
    fund_id: String,
    read: ReadRefund,
    bank_account: BankAccount,
    reason: Option<String>,
) -> Result<RefundCreation, OverpaymentError> {
    let ReadRefund {
        refund_date,
        transfer_type,
    } = read;
    // REF-090 — the refund procedure shows the method the refund was paid by.
    let payment_method = match transfer_type {
        BankEntryType::PatientCheck => PaymentMethod::Check,
        BankEntryType::PatientCreditCard => PaymentMethod::BankCard,
        BankEntryType::FundOutgoingWire => PaymentMethod::BankTransfer,
        _ => PaymentMethod::None,
    };
    let received = source.received_amount();
    let refund_procedure = source.refund(refund_date, payment_method)?;
    let group = FundPaymentGroup::refund(
        fund_id,
        refund_date,
        received,
        refund_procedure.id.clone(),
    )
    .map_err(|e| {
        tracing::error!(target: BACKEND, err = ?e, "Failed to build the refund fund payment group");
        OverpaymentTask::DatabaseError
    })?;
    let entry = BankEntry::refund(refund_date, received, transfer_type, bank_account);
    let refund = ProcedureRefund::new(
        source.id.clone(),
        refund_procedure.id.clone(),
        group.id.clone(),
        entry.id.clone(),
        refund_date.format("%Y-%m-%d").to_string(),
        reason,
        source.payment_status,
    )?;
    Ok(RefundCreation {
        refund_procedure,
        group,
        entry,
        refund,
        source: source.become_overpaid(),
    })
}

#[cfg(test)]
#[path = "orchestrator_tests.rs"]
mod tests;
