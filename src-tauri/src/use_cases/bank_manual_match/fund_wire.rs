use std::collections::HashMap;

use chrono::NaiveDate;

use super::error::{BankManualMatchError, BankManualMatchTask};
use super::orchestrator::{
    distinct, same_selection, BankEntryEdit, BankManualMatchOrchestrator, BankManualMatchResult,
};
use super::uow::{BankEntryChange, BankEntryDeletion, BankEntrySelection, BankEntryWrites};
use crate::context::bank::{BankEntry, BankEntryType, BankError};
use crate::context::fund::{FundError, FundPaymentGroup, FundPaymentGroupStatus};
use crate::context::procedure::Procedure;
use crate::BACKEND;

/// A fund's wire: recorded, edited and deleted with the groups it settles.
impl BankManualMatchOrchestrator {
    /// R7 — Create a FUND bank transfer, link it to the selected groups,
    /// update procedure statuses and group statuses (BankPaid).
    pub async fn create_fund_transfer(
        &self,
        bank_account_id: String,
        transfer_date: String,
        group_ids: Vec<String>,
    ) -> Result<BankManualMatchResult, BankManualMatchError> {
        // BSM-020, BSM-021 — the form's fields first, nothing read before.
        let group_ids = distinct(group_ids);
        let confirmed_date =
            BankEntry::read_form(Some(&bank_account_id), &transfer_date, group_ids.len())?;
        let transfer_date = confirmed_date.format("%Y-%m-%d").to_string();

        // Compute total amount from groups
        let total_amount = self.compute_fund_groups_amount(&group_ids).await?;

        let transfer = self
            .bank_transfer_service
            .prepare_transfer(
                transfer_date,
                total_amount,
                BankEntryType::FundWire,
                bank_account_id,
            )
            .await?;
        let transfer_id = transfer.id.clone();
        let (procedures, group_statuses) = self
            .plan_fund_settlement(&[], &group_ids, confirmed_date)
            .await?;
        let linked_count = group_ids.len();
        self.write_entry(BankEntryWrites {
            new_group: None,
            entry: BankEntryChange::New(transfer),
            selection: BankEntrySelection::FundGroups(group_ids),
            procedures,
            group_statuses,
        })
        .await?;

        Ok(BankManualMatchResult {
            transfer_id,
            linked_count,
        })
    }

    /// BSM-051 — Record a fund's wire on open procedures of one fund: their
    /// group is created and settled by the wire in one write (BSM-054).
    pub async fn create_fund_wire_from_procedures(
        &self,
        bank_account_id: String,
        transfer_date: String,
        fund_id: String,
        procedure_ids: Vec<String>,
    ) -> Result<BankManualMatchResult, BankManualMatchError> {
        // BSM-052 — the form's fields first, nothing read before.
        let procedure_ids = distinct(procedure_ids);
        let wire_date =
            BankEntry::read_form(Some(&bank_account_id), &transfer_date, procedure_ids.len())?;
        let transfer_date = wire_date.format("%Y-%m-%d").to_string();

        // BSM-053 — every selected procedure is an open procedure of the fund,
        // judged in the selection's order by the one definition of open (BAS-112).
        let open: HashMap<String, i64> = self
            .procedure_service
            .find_open_by_fund_with_patient(&fund_id)
            .await?
            .into_iter()
            .map(|p| (p.procedure_id, p.billed_amount))
            .collect();
        let mut total_amount = 0;
        for procedure_id in &procedure_ids {
            let billed =
                open.get(procedure_id)
                    .ok_or_else(|| BankManualMatchTask::ProcedureNotOpen {
                        procedure_id: procedure_id.clone(),
                    })?;
            total_amount += billed;
        }

        let transfer = self
            .bank_transfer_service
            .prepare_transfer(
                transfer_date,
                total_amount,
                BankEntryType::FundWire,
                bank_account_id,
            )
            .await?;
        let transfer_id = transfer.id.clone();

        // BSM-051 — the group as BAS-115 maps it, born Active then settled.
        let group = FundPaymentGroup::new(fund_id, wire_date, total_amount, procedure_ids.clone())?;
        let mut settled = group.clone();
        settled.confirm_bank_payment()?;
        let mut procedures = Vec::with_capacity(procedure_ids.len());
        for procedure in self
            .procedure_service
            .read_procedures_by_ids(procedure_ids.clone())
            .await?
        {
            procedures.push(procedure.settle_by_fund_wire(wire_date)?);
        }

        let linked_count = procedures.len();
        self.write_entry(BankEntryWrites {
            entry: BankEntryChange::New(transfer),
            selection: BankEntrySelection::FundGroups(vec![group.id.clone()]),
            procedures,
            group_statuses: vec![(group.id.clone(), settled.status)],
            new_group: Some(group),
        })
        .await?;

        Ok(BankManualMatchResult {
            transfer_id,
            linked_count,
        })
    }

    /// R9 — Update a FUND transfer: change date and/or groups.
    /// Reverts old groups (Active), applies new groups (BankPaid).
    pub async fn update_fund_transfer(
        &self,
        transfer_id: String,
        new_transfer_date: String,
        new_group_ids: Vec<String>,
    ) -> Result<BankEntryEdit, BankManualMatchError> {
        // BSM-030, BSM-021 — the form's fields first, nothing read before.
        let new_group_ids = distinct(new_group_ids);
        let new_date = BankEntry::read_form(None, &new_transfer_date, new_group_ids.len())?;
        let new_transfer_date = new_date.format("%Y-%m-%d").to_string();

        // R4 — Immutable type guard: must be a FUND transfer (checked before any mutation).
        let transfer = self
            .bank_transfer_service
            .read_transfer(&transfer_id)
            .await?
            .ok_or_else(|| BankError::TransferNotFound {
                bank_transfer_id: transfer_id.clone(),
            })?;
        if transfer.transfer_type != BankEntryType::FundWire {
            return Err(BankManualMatchTask::WrongTransferType.into());
        }

        // BSM-031 reads what the entry holds.
        let old_group_ids = self
            .transfer_link_repo
            .get_fund_group_ids(&transfer_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "update_fund_transfer: get_fund_group_ids failed");
                BankError::DatabaseError
            })?;
        // BSM-031 — an edit that changes nothing writes nothing.
        if new_date == transfer.transfer_date && same_selection(&old_group_ids, &new_group_ids) {
            return Ok(BankEntryEdit::Unchanged);
        }

        // BSM-034 — everything is checked and decided before the one write.
        let total_amount = self.compute_fund_groups_amount(&new_group_ids).await?;
        let updated = crate::context::bank::BankEntry::with_id(
            transfer.id.clone(),
            new_transfer_date,
            total_amount,
            BankEntryType::FundWire,
            transfer.bank_account,
        )?;
        self.bank_transfer_service
            .ensure_account_exists(&updated)
            .await?;
        let (procedures, group_statuses) = self
            .plan_fund_settlement(&old_group_ids, &new_group_ids, new_date)
            .await?;
        let linked_count = new_group_ids.len();
        self.write_entry(BankEntryWrites {
            new_group: None,
            entry: BankEntryChange::Edited(updated),
            selection: BankEntrySelection::FundGroups(new_group_ids),
            procedures,
            group_statuses,
        })
        .await?;

        Ok(BankEntryEdit::Updated {
            result: BankManualMatchResult {
                transfer_id,
                linked_count,
            },
        })
    }

    /// R8 — Delete a FUND transfer: hard-delete transfer, revert all linked groups (Active).
    pub async fn delete_fund_transfer(
        &self,
        transfer_id: String,
    ) -> Result<(), BankManualMatchError> {
        // R4 — Immutable type guard.
        let transfer = self
            .bank_transfer_service
            .read_transfer(&transfer_id)
            .await?
            .ok_or_else(|| BankError::TransferNotFound {
                bank_transfer_id: transfer_id.clone(),
            })?;
        if transfer.transfer_type != BankEntryType::FundWire {
            return Err(BankManualMatchTask::WrongTransferType.into());
        }

        let group_ids = self
            .transfer_link_repo
            .get_fund_group_ids(&transfer_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "delete_fund_transfer: get_fund_group_ids failed");
                BankError::DatabaseError
            })?;

        // BSM-040 — everything is decided before the one write; nothing is settled.
        let (procedures, group_statuses) = self
            .plan_fund_settlement(&group_ids, &[], transfer.transfer_date)
            .await?;
        self.delete_entry(BankEntryDeletion {
            entry_id: transfer_id,
            procedures,
            group_statuses,
        })
        .await
    }

    /// What reverting `reverted` and settling `settled` on `confirmed_date` makes
    /// of their procedures and groups, written nowhere yet. A group in both ends
    /// as if it had been reverted, then settled; any other group already settled
    /// or locked is refused (BSM-037).
    async fn plan_fund_settlement(
        &self,
        reverted: &[String],
        settled: &[String],
        confirmed_date: NaiveDate,
    ) -> Result<(Vec<Procedure>, Vec<(String, FundPaymentGroupStatus)>), BankManualMatchError> {
        let mut procedures: HashMap<String, Procedure> = HashMap::new();
        let mut statuses: HashMap<String, FundPaymentGroupStatus> = HashMap::new();
        let mut reverted_groups: HashMap<String, FundPaymentGroup> = HashMap::new();
        for group_id in reverted {
            // A group that is not found has nothing to revert.
            let Some(mut group) = self.fund_payment_service.read_group(group_id).await? else {
                continue;
            };
            for procedure in self.read_group_procedures(&group).await? {
                procedures.insert(procedure.id.clone(), procedure.revert_fund_payment());
            }
            group.revert_bank_payment();
            statuses.insert(group_id.clone(), group.status);
            reverted_groups.insert(group_id.clone(), group);
        }
        for group_id in settled {
            let mut group = match reverted_groups.remove(group_id) {
                Some(group) => group,
                None => self
                    .fund_payment_service
                    .read_group(group_id)
                    .await?
                    .ok_or_else(|| FundError::PaymentGroupNotFound {
                        fund_payment_group_id: group_id.clone(),
                    })?,
            };
            group.confirm_bank_payment()?;
            for procedure in self.read_group_procedures(&group).await? {
                let current = procedures.remove(&procedure.id).unwrap_or(procedure);
                procedures.insert(
                    current.id.clone(),
                    current.settle_by_fund_group(confirmed_date)?,
                );
            }
            statuses.insert(group_id.clone(), group.status);
        }
        Ok((
            procedures.into_values().collect(),
            statuses.into_iter().collect(),
        ))
    }

    async fn read_group_procedures(
        &self,
        group: &FundPaymentGroup,
    ) -> Result<Vec<Procedure>, BankManualMatchError> {
        let procedure_ids = group.lines.iter().map(|l| l.procedure_id.clone()).collect();
        Ok(self
            .procedure_service
            .read_procedures_by_ids(procedure_ids)
            .await?)
    }

    async fn compute_fund_groups_amount(
        &self,
        group_ids: &[String],
    ) -> Result<i64, BankManualMatchError> {
        let mut total = 0i64;
        for group_id in group_ids {
            let group = self
                .fund_payment_service
                .read_group(group_id)
                .await?
                .ok_or_else(|| FundError::PaymentGroupNotFound {
                    fund_payment_group_id: group_id.clone(),
                })?;
            total += group.total_amount;
        }
        if total <= 0 {
            return Err(BankError::AmountNotPositive.into());
        }
        Ok(total)
    }
}
