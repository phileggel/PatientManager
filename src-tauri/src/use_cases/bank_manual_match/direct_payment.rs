use std::collections::HashMap;

use chrono::NaiveDate;

use super::error::{BankManualMatchError, BankManualMatchTask};
use super::orchestrator::{
    distinct, same_selection, BankEntryEdit, BankManualMatchOrchestrator, BankManualMatchResult,
};
use super::uow::{BankEntryChange, BankEntryDeletion, BankEntrySelection, BankEntryWrites};
use crate::context::bank::{BankEntry, BankEntryType, BankError};
use crate::context::procedure::{PaymentMethod, Procedure, ProcedureError};
use crate::BACKEND;

/// A direct payment: recorded, edited and deleted with the procedures it pays.
impl BankManualMatchOrchestrator {
    /// R15 — Create a direct payment transfer, link it to selected procedures,
    /// update procedure statuses to DirectlyPaid.
    ///
    /// Rejects `FundOutgoingWire` (REF-080) — that variant is reserved for the
    /// overpayment refund flow — and a fund's wire, which is no direct payment
    /// (BSM-027).
    pub async fn create_direct_transfer(
        &self,
        bank_account_id: String,
        transfer_date: String,
        transfer_type: BankEntryType,
        procedure_ids: Vec<String>,
    ) -> Result<BankManualMatchResult, BankManualMatchError> {
        // BSM-020, BSM-021 — the form's fields first; a direct payment's account is not
        // asked of the form: the bank context records it on its technical account (BSM-026).
        let procedure_ids = distinct(procedure_ids);
        let confirmed_date = BankEntry::read_form(
            transfer_type.asked_account(&bank_account_id),
            &transfer_date,
            procedure_ids.len(),
        )?;
        let transfer_date = confirmed_date.format("%Y-%m-%d").to_string();
        transfer_type.ensure_not_refund_only_variant()?;
        if !transfer_type.is_patient_payment() {
            return Err(BankManualMatchTask::WrongTransferType.into());
        }

        let total_amount = self.compute_procedures_amount(&procedure_ids).await?;

        let transfer = self
            .bank_transfer_service
            .prepare_transfer(transfer_date, total_amount, transfer_type, bank_account_id)
            .await?;
        let transfer_id = transfer.id.clone();
        let payment_method = transfer_type_to_payment_method(transfer_type);
        let procedures = self
            .plan_direct_payment(&[], &procedure_ids, payment_method, confirmed_date)
            .await?;
        let linked_count = procedures.len();
        self.write_entry(BankEntryWrites {
            new_group: None,
            entry: BankEntryChange::New(transfer),
            selection: BankEntrySelection::Procedures(procedure_ids),
            procedures,
            group_statuses: vec![],
        })
        .await?;

        Ok(BankManualMatchResult {
            transfer_id,
            linked_count,
        })
    }

    /// R17 — Update a direct transfer: change date and/or procedures.
    pub async fn update_direct_transfer(
        &self,
        transfer_id: String,
        new_transfer_date: String,
        new_procedure_ids: Vec<String>,
    ) -> Result<BankEntryEdit, BankManualMatchError> {
        // BSM-030, BSM-021 — the form's fields first, nothing read before.
        let new_procedure_ids = distinct(new_procedure_ids);
        let new_date = BankEntry::read_form(None, &new_transfer_date, new_procedure_ids.len())?;
        let new_transfer_date = new_date.format("%Y-%m-%d").to_string();

        // R4 — Immutable type guard (checked before any mutation).
        let transfer = self.read_direct_transfer(&transfer_id).await?;

        // BSM-031 reads what the entry holds.
        let old_procedure_ids = self
            .transfer_link_repo
            .get_procedure_ids(&transfer_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "update_direct_transfer: get_procedure_ids failed");
                BankError::DatabaseError
            })?;
        // BSM-031 — an edit that changes nothing writes nothing.
        if new_date == transfer.transfer_date
            && same_selection(&old_procedure_ids, &new_procedure_ids)
        {
            return Ok(BankEntryEdit::Unchanged);
        }

        // BSM-034 — everything is checked and decided before the one write.
        let total_amount = self.compute_procedures_amount(&new_procedure_ids).await?;
        let transfer_type = transfer.transfer_type;
        let payment_method = transfer_type_to_payment_method(transfer_type);
        let updated = crate::context::bank::BankEntry::with_id(
            transfer.id.clone(),
            new_transfer_date,
            total_amount,
            transfer_type,
            transfer.bank_account,
        )?;
        self.bank_transfer_service
            .ensure_account_exists(&updated)
            .await?;
        let procedures = self
            .plan_direct_payment(
                &old_procedure_ids,
                &new_procedure_ids,
                payment_method,
                new_date,
            )
            .await?;
        let linked_count = new_procedure_ids.len();
        self.write_entry(BankEntryWrites {
            new_group: None,
            entry: BankEntryChange::Edited(updated),
            selection: BankEntrySelection::Procedures(new_procedure_ids),
            procedures,
            group_statuses: vec![],
        })
        .await?;

        Ok(BankEntryEdit::Updated {
            result: BankManualMatchResult {
                transfer_id,
                linked_count,
            },
        })
    }

    /// R16 — Delete a direct transfer: hard-delete, revert all linked procedures to Created.
    pub async fn delete_direct_transfer(
        &self,
        transfer_id: String,
    ) -> Result<(), BankManualMatchError> {
        // R4 — Immutable type guard (checked before any mutation).
        let transfer = self.read_direct_transfer(&transfer_id).await?;

        let procedure_ids = self
            .transfer_link_repo
            .get_procedure_ids(&transfer_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "delete_direct_transfer: get_procedure_ids failed");
                BankError::DatabaseError
            })?;

        // BSM-040 — everything is decided before the one write; nothing is paid.
        let procedures = self
            .plan_direct_payment(
                &procedure_ids,
                &[],
                transfer_type_to_payment_method(transfer.transfer_type),
                transfer.transfer_date,
            )
            .await?;
        self.delete_entry(BankEntryDeletion {
            entry_id: transfer_id,
            procedures,
            group_statuses: vec![],
        })
        .await
    }

    /// A direct payment the patient made: a check, card or cash transfer
    /// linked to no fund payment group. A fund's wire is not one, nor is a
    /// refund's transfer (REF-110, linked to its refund group, REF-120), which
    /// only the refund's cancellation removes (REF-210).
    async fn read_direct_transfer(
        &self,
        transfer_id: &str,
    ) -> Result<BankEntry, BankManualMatchError> {
        let transfer = self
            .bank_transfer_service
            .read_transfer(transfer_id)
            .await?
            .ok_or_else(|| BankError::TransferNotFound {
                bank_transfer_id: transfer_id.to_string(),
            })?;
        if !transfer.transfer_type.is_patient_payment() {
            return Err(BankManualMatchTask::WrongTransferType.into());
        }
        let fund_groups = self
            .transfer_link_repo
            .get_fund_group_ids(transfer_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "read_direct_transfer: get_fund_group_ids failed");
                BankError::DatabaseError
            })?;
        if !fund_groups.is_empty() {
            return Err(BankManualMatchTask::WrongTransferType.into());
        }
        Ok(transfer)
    }

    /// What reverting `reverted` and paying `paid` directly makes of those
    /// procedures, written nowhere yet. A procedure in both ends paid; any other
    /// procedure that is not `Created` is refused (BSM-039).
    async fn plan_direct_payment(
        &self,
        reverted: &[String],
        paid: &[String],
        payment_method: PaymentMethod,
        confirmed_date: NaiveDate,
    ) -> Result<Vec<Procedure>, BankManualMatchError> {
        let mut procedures: HashMap<String, Procedure> = HashMap::new();
        for procedure in self
            .procedure_service
            .read_procedures_by_ids(reverted.to_vec())
            .await?
        {
            procedures.insert(procedure.id.clone(), procedure.revert_direct_payment());
        }
        let mut read: HashMap<String, Procedure> = self
            .procedure_service
            .read_procedures_by_ids(paid.to_vec())
            .await?
            .into_iter()
            .map(|p| (p.id.clone(), p))
            .collect();
        // In the selection's order, so the refusal names its first procedure.
        for procedure_id in paid {
            // An unknown one was refused before (BSM-036).
            let Some(procedure) = read.remove(procedure_id) else {
                continue;
            };
            let current = procedures.remove(&procedure.id).unwrap_or(procedure);
            let paid = current.pay_directly(payment_method, confirmed_date)?;
            procedures.insert(paid.id.clone(), paid);
        }
        Ok(procedures.into_values().collect())
    }

    async fn compute_procedures_amount(
        &self,
        procedure_ids: &[String],
    ) -> Result<i64, BankManualMatchError> {
        let procedures = self
            .procedure_service
            .read_procedures_by_ids(procedure_ids.to_vec())
            .await?;
        // BSM-036 — a procedure the read did not return does not exist.
        if let Some(missing) = procedure_ids
            .iter()
            .find(|id| !procedures.iter().any(|p| &p.id == *id))
        {
            return Err(ProcedureError::ProcedureNotFound {
                procedure_id: missing.clone(),
            }
            .into());
        }
        let total: i64 = procedures.iter().map(|p| p.billed_amount).sum();
        if total <= 0 {
            return Err(BankError::AmountNotPositive.into());
        }
        Ok(total)
    }
}

fn transfer_type_to_payment_method(t: BankEntryType) -> PaymentMethod {
    match t {
        BankEntryType::PatientCheck => PaymentMethod::Check,
        BankEntryType::PatientCreditCard => PaymentMethod::BankCard,
        BankEntryType::PatientCash => PaymentMethod::Cash,
        BankEntryType::FundWire => PaymentMethod::BankTransfer,
        // OutgoingWire is an overpayment refund type — not a patient payment method
        BankEntryType::FundOutgoingWire => PaymentMethod::None,
    }
}
