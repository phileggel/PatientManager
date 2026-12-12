use std::sync::Arc;

use chrono::Local;

use crate::context::bank::{
    BankAccountService, BankEntry, BankEntryLinkRepository, BankEntryService, BankEntryType,
    BankError,
};
use crate::context::fund::{FundPaymentGroup, FundPaymentService};
use crate::context::procedure::{
    PaymentMethod, Procedure, ProcedureRefund, ProcedureRefundRepository, ProcedureService,
    ProcedureStatus,
};
use crate::shared::logger::BACKEND;

use super::domain::{CreateOverpaymentRequest, ProcedureRefundInfo, ReadRefund};
use super::error::{OverpaymentError, OverpaymentTask};

/// Orchestrator for the overpayment refund feature (REF).
/// Cross-context: coordinates Procedure, Fund, and Bank bounded contexts.
pub struct OverpaymentOrchestrator {
    procedure_service: Arc<ProcedureService>,
    fund_payment_service: Arc<FundPaymentService>,
    bank_transfer_service: Arc<BankEntryService>,
    bank_account_service: Arc<BankAccountService>,
    transfer_link_repo: Arc<dyn BankEntryLinkRepository>,
    procedure_refund_repo: Arc<dyn ProcedureRefundRepository>,
}

impl OverpaymentOrchestrator {
    pub fn new(
        procedure_service: Arc<ProcedureService>,
        fund_payment_service: Arc<FundPaymentService>,
        bank_transfer_service: Arc<BankEntryService>,
        bank_account_service: Arc<BankAccountService>,
        transfer_link_repo: Arc<dyn BankEntryLinkRepository>,
        procedure_refund_repo: Arc<dyn ProcedureRefundRepository>,
    ) -> Self {
        Self {
            procedure_service,
            fund_payment_service,
            bank_transfer_service,
            bank_account_service,
            transfer_link_repo,
            procedure_refund_repo,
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

    /// Create an overpayment refund record (REF-050 to REF-160).
    ///
    /// Executes the full creation cascade. Each step is sequential;
    /// on any failure the caller is responsible for returning the error.
    /// Partial state can occur if the process fails mid-way — this is an accepted
    /// trade-off consistent with the rest of the codebase which does not use
    /// a distributed transaction manager. Each record ID is persisted into
    /// `ProcedureRefund` only after all records are created (REF-130).
    #[expect(
        clippy::too_many_lines,
        reason = "one cascade, read in the order of its rules; #390 rewrites it as one transaction"
    )]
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

        // Step 1 — Load source procedure, verify eligibility (REF-010)
        let source = self
            .procedure_service
            .read_procedure(&req.source_procedure_id)
            .await?
            .ok_or_else(|| OverpaymentTask::SourceProcedureNotFound {
                id: req.source_procedure_id.clone(),
            })?;

        if !matches!(
            source.payment_status,
            ProcedureStatus::FundPaid | ProcedureStatus::PartiallyFundPaid
        ) {
            return Err(OverpaymentTask::SourceNotRefundable.into());
        }

        // Step 2 — Full refund only: amount must equal source amount (REF-020)
        let source_amount = source.billed_amount;

        // Steps 3 to 6 — REF-045: the date (REF-030), the transfer type (REF-060),
        // the account's presence (REF-070) and the reason (REF-040), every refusal
        // at once, before anything is written.
        let ReadRefund {
            refund_date,
            transfer_type,
        } = req.read(source.confirmed_payment_date, Local::now().date_naive())?;
        // The date as read, never the raw text (a blank around it, a one-digit month).
        let read_date = refund_date.format("%Y-%m-%d").to_string();
        let bank_account = self
            .bank_account_service
            .read_account(&req.bank_account_id)
            .await
            .map_err(|e| match e {
                BankError::BankAccountNotFound { .. } => OverpaymentTask::BankAccountNotFound {
                    id: req.bank_account_id.clone(),
                },
                _ => {
                    tracing::error!(target: BACKEND, err = ?e, "REF-070: bank account service failed");
                    OverpaymentTask::DatabaseError
                }
            })?;

        let previous_payment_status = source.payment_status;

        // Step 7 — Create refund Procedure (REF-090 + REF-100).
        // OverpaymentRefund status is assigned directly (bypasses lifecycle transitions).
        // Negative billed_amount is allowed. payment_method maps from transfer_type so it
        // appears in the procedure-list column. confirmed_payment_date = refund_date
        // (refund is executed at that date). fund_reconciliation_date = refund_date because
        // the refund procedure immediately enters a refund FundPaymentGroup (FPM-320 / PRO-250).
        let refund_payment_method = match transfer_type {
            BankEntryType::PatientCheck => PaymentMethod::Check,
            BankEntryType::PatientCreditCard => PaymentMethod::BankCard,
            BankEntryType::FundOutgoingWire => PaymentMethod::BankTransfer,
            _ => PaymentMethod::None,
        };
        let refund_procedure = self
            .procedure_service
            .create_procedure(
                source.patient_id.clone(),
                source.fund_id.clone(),
                source.procedure_type_id.clone(),
                refund_date,
                -source_amount,
                refund_payment_method,
                Some(refund_date),
                Some(refund_date),
                Some(-source_amount),
                ProcedureStatus::OverpaymentRefund,
            )
            .await?;

        // Step 8 — Create refund FundPaymentGroup (REF-100)
        let fund_id = source
            .fund_id
            .clone()
            .ok_or_else(|| OverpaymentTask::SourceHasNoFund {
                id: source.id.clone(),
            })?;

        let refund_group = FundPaymentGroup::refund(
            fund_id,
            refund_date,
            source_amount,
            refund_procedure.id.clone(),
        )
        .map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "Failed to build the refund fund payment group");
            OverpaymentTask::DatabaseError
        })?;

        let refund_group = self
            .fund_payment_service
            .persist_refund_group(refund_group)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "create_overpayment: persist_refund_group failed");
                OverpaymentTask::DatabaseError
            })?;

        // Step 9 — Create refund BankEntry (REF-110)
        // Uses BankEntry::restore() via persist_refund_transfer to bypass positive-amount check.
        let transfer_id = uuid::Uuid::new_v4().to_string();
        let refund_transfer = BankEntry::restore(
            transfer_id,
            read_date.clone(),
            -source_amount,
            transfer_type,
            bank_account,
        );

        let refund_transfer = self
            .bank_transfer_service
            .persist_refund_transfer(refund_transfer, true)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e,"Failed to persist refund bank transfer");
                OverpaymentTask::DatabaseError
            })?;

        // Step 10 — Create BankTransferLink (REF-120)
        self.transfer_link_repo
            .link_fund_groups(&refund_transfer.id, std::slice::from_ref(&refund_group.id))
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e,"Failed to link refund bank transfer to fund group");
                OverpaymentTask::DatabaseError
            })?;

        // Step 11 — Create ProcedureRefund record (REF-130)
        let procedure_refund = ProcedureRefund::new(
            source.id.clone(),
            refund_procedure.id.clone(),
            refund_group.id.clone(),
            refund_transfer.id.clone(),
            read_date,
            req.reason.clone(),
            previous_payment_status,
        )?;

        self.procedure_refund_repo
            .create_procedure_refund(&procedure_refund)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e,"Failed to persist procedure refund record");
                OverpaymentTask::DatabaseError
            })?;

        // Step 12 — Update source procedure status to Overpaid (REF-160)
        let updated_source = Procedure::restore(
            source.id.clone(),
            source.patient_id,
            source.fund_id,
            source.procedure_type_id,
            source.procedure_date,
            source.billed_amount,
            source.payment_method,
            source.fund_reconciliation_date,
            source.confirmed_payment_date,
            source.paid_amount,
            ProcedureStatus::Overpaid,
        );

        self.procedure_service
            .update_procedure(updated_source)
            .await?;

        tracing::info!(
            target: BACKEND,
            source_procedure_id = %req.source_procedure_id,
            refund_procedure_id = %refund_procedure.id,
            "Overpayment refund created successfully"
        );

        Ok(())
    }

    /// Cancel an overpayment refund, reversing the full creation cascade (REF-210).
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

        // Look up the ProcedureRefund record
        let refund_record = self
            .procedure_refund_repo
            .find_by_source_procedure_id(source_procedure_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e,"DB error finding refund record by source");
                OverpaymentTask::DatabaseError
            })?
            .ok_or(OverpaymentTask::RefundRecordNotFound)?;

        // 1. Revert source procedure status to previous_payment_status
        let source = self
            .procedure_service
            .read_procedure(source_procedure_id)
            .await?
            .ok_or_else(|| OverpaymentTask::SourceProcedureNotFound {
                id: source_procedure_id.to_string(),
            })?;

        let reverted_source = Procedure::restore(
            source.id.clone(),
            source.patient_id,
            source.fund_id,
            source.procedure_type_id,
            source.procedure_date,
            source.billed_amount,
            source.payment_method,
            source.fund_reconciliation_date,
            source.confirmed_payment_date,
            source.paid_amount,
            refund_record.previous_payment_status,
        );
        self.procedure_service
            .update_procedure(reverted_source)
            .await?;

        // 2. Delete ProcedureRefund link
        self.procedure_refund_repo
            .delete_procedure_refund(&refund_record.id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e,"Failed to delete procedure refund record");
                OverpaymentTask::DatabaseError
            })?;

        // 3. Delete BankTransferLink
        self.transfer_link_repo
            .unlink_all_fund_groups(&refund_record.refund_bank_transfer_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e,"Failed to unlink bank transfer fund groups");
                OverpaymentTask::DatabaseError
            })?;

        // 4. Delete refund BankEntry
        self.bank_transfer_service
            .delete_transfer(&refund_record.refund_bank_transfer_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e,"Failed to delete refund bank transfer");
                OverpaymentTask::DatabaseError
            })?;

        // 5. Delete refund FundPaymentGroup (and its lines)
        self.fund_payment_service
            .delete_lines_by_group(&refund_record.refund_fund_payment_group_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e,"Failed to delete refund fund payment lines");
                OverpaymentTask::DatabaseError
            })?;
        self.fund_payment_service
            .delete_group(refund_record.refund_fund_payment_group_id.clone())
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e,"Failed to delete refund fund payment group");
                OverpaymentTask::DatabaseError
            })?;

        // 6. Delete refund Procedure; steps 2 and 5 removed what referred to it
        if !self
            .procedure_service
            .delete_procedure(&refund_record.refund_procedure_id)
            .await?
        {
            tracing::error!(target: BACKEND, procedure_id = %refund_record.refund_procedure_id, "Refund procedure not deleted after its records were removed");
            return Err(OverpaymentTask::DatabaseError.into());
        }

        tracing::info!(
            target: BACKEND,
            source_procedure_id = %source_procedure_id,
            "Overpayment refund cancelled successfully"
        );

        Ok(())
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

    /// REF-070 — the bank account of the source's original bank transfer, when it
    /// resolves to an existing account: procedure → fund group → bank transfer.
    pub async fn get_source_bank_account(
        &self,
        source_procedure_id: &str,
    ) -> Result<Option<String>, OverpaymentError> {
        let Some(group_id) = self
            .fund_payment_service
            .find_group_id_by_procedure(source_procedure_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "DB error finding the source's group");
                OverpaymentTask::DatabaseError
            })?
        else {
            return Ok(None);
        };
        let Some(transfer_id) = self
            .transfer_link_repo
            .get_transfer_for_fund_group(&group_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "DB error finding the source's transfer");
                OverpaymentTask::DatabaseError
            })?
        else {
            return Ok(None);
        };
        let Some(transfer) = self
            .bank_transfer_service
            .read_transfer(&transfer_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "DB error reading the source's transfer");
                OverpaymentTask::DatabaseError
            })?
        else {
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

#[cfg(test)]
#[path = "orchestrator_tests.rs"]
mod tests;
