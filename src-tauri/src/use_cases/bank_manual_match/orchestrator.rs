use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::context::bank::{
    BankEntry, BankEntryLinkRepository, BankEntryService, BankEntryType, BankError,
};
use crate::context::fund::{
    FundError, FundPaymentGroup, FundPaymentGroupStatus, FundPaymentService,
};
use crate::context::procedure::{
    PaymentMethod, Procedure, ProcedureError, ProcedureService, ProcedureStatus,
};

use super::error::{BankManualMatchError, BankManualMatchTask};
use super::uow::{
    delete_bank_entry, write_bank_entry, BankEntryChange, BankEntryDeletion, BankEntrySelection,
    BankEntryTransactionManager, BankEntryWrites,
};
use crate::BACKEND;

/// Number of days before the transfer/payment date within which to search for eligible items (R6, R14).
const WINDOW_DAYS: i64 = 7;

/// Sentinel dates for "all dates" range (used by the expanded search, R12/R20).
/// `from_ymd_opt` returns `Option`; the `expect` calls below are compile-time
/// invariants (year 1/year 9999 are always valid Gregorian dates).
#[allow(clippy::expect_used)]
fn all_dates_min() -> NaiveDate {
    NaiveDate::from_ymd_opt(1, 1, 1).expect("sentinel date is valid")
}
#[allow(clippy::expect_used)]
fn all_dates_max() -> NaiveDate {
    NaiveDate::from_ymd_opt(9999, 12, 31).expect("sentinel date is valid")
}

/// A fund payment group candidate for a FUND transfer (R6)
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct FundGroupCandidate {
    pub group_id: String,
    pub fund_id: String,
    pub payment_date: String,
    pub total_amount: i64,
}

/// BSM-060 — a fund's wire and the number of fund payment groups it settles (its
/// links, whatever the groups' status), 0 when it settles none.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct FundWireSettlement {
    pub wire: BankEntry,
    pub settled_group_count: u32,
}

/// A procedure candidate for a direct payment (R14)
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct DirectPaymentProcedureCandidate {
    pub procedure_id: String,
    pub patient_id: String,
    pub procedure_date: String,
    pub billed_amount: i64,
}

/// An open procedure of a fund, for a wire with no payment statement (BSM-050)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct FundWireProcedureCandidate {
    pub procedure_id: String,
    pub patient_name: String,
    pub procedure_date: String,
    pub billed_amount: i64,
}

/// Result of creating a bank transfer with links
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct BankManualMatchResult {
    pub transfer_id: String,
    pub linked_count: usize,
}

/// What an edit of a bank entry did (BSM-031).
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(tag = "outcome")]
pub enum BankEntryEdit {
    /// The bank entry was written.
    Updated { result: BankManualMatchResult },
    /// The date and the selection equal the stored ones: nothing written.
    Unchanged,
}

/// BSM-028 — a selection is a set: each id once, in the order it first appears.
fn distinct(ids: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    ids.into_iter()
        .filter(|id| seen.insert(id.clone()))
        .collect()
}

/// Whether two selections hold the same ids, order and repeats aside
/// (BSM-031).
fn same_selection(stored: &[String], sent: &[String]) -> bool {
    stored.iter().collect::<HashSet<_>>() == sent.iter().collect::<HashSet<_>>()
}

pub struct BankManualMatchOrchestrator {
    bank_transfer_service: Arc<BankEntryService>,
    transfer_link_repo: Arc<dyn BankEntryLinkRepository>,
    fund_payment_service: Arc<FundPaymentService>,
    procedure_service: Arc<ProcedureService>,
    bank_entry_writes: Arc<dyn BankEntryTransactionManager>,
}

impl BankManualMatchOrchestrator {
    pub fn new(
        bank_transfer_service: Arc<BankEntryService>,
        transfer_link_repo: Arc<dyn BankEntryLinkRepository>,
        fund_payment_service: Arc<FundPaymentService>,
        procedure_service: Arc<ProcedureService>,
        bank_entry_writes: Arc<dyn BankEntryTransactionManager>,
    ) -> Self {
        Self {
            bank_transfer_service,
            transfer_link_repo,
            fund_payment_service,
            procedure_service,
            bank_entry_writes,
        }
    }

    /// BSM-034 — Write a bank entry and all it changes in one transaction
    /// (ADR-003), then notify through the owning services.
    async fn write_entry(&self, writes: BankEntryWrites) -> Result<(), BankManualMatchError> {
        let procedures_changed = !writes.procedures.is_empty();
        let groups_changed = writes.new_group.is_some() || !writes.group_statuses.is_empty();
        write_bank_entry(self.bank_entry_writes.as_ref(), writes)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "write_entry: unit of work failed");
                BankError::DatabaseError
            })?;
        self.bank_transfer_service.notify_transfers_updated();
        if procedures_changed {
            self.procedure_service.notify_procedures_updated();
        }
        if groups_changed {
            self.fund_payment_service.notify_group_updated();
        }
        Ok(())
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
                procedures.insert(procedure.id.clone(), reverted_from_fund(procedure));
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

    // ======================================================================
    // FUND transfers
    // ======================================================================

    /// R6 — Return Active fund payment groups whose payment_date is in
    /// [transfer_date - WINDOW_DAYS, transfer_date].
    pub async fn get_unsettled_fund_groups(
        &self,
        transfer_date: &str,
    ) -> Result<Vec<FundGroupCandidate>, BankManualMatchError> {
        let date = parse_date(transfer_date)?;
        let date_min = date - chrono::Duration::days(WINDOW_DAYS);

        let groups = self.fund_payment_service.read_all_groups().await?;
        let candidates = groups
            .into_iter()
            .filter(|g| !g.is_locked && g.payment_date >= date_min && g.payment_date <= date)
            .map(group_to_candidate)
            .collect();

        Ok(candidates)
    }

    /// R12 — All Active groups, no date constraint (expanded search).
    pub async fn get_all_unsettled_fund_groups(
        &self,
    ) -> Result<Vec<FundGroupCandidate>, BankManualMatchError> {
        let groups = self.fund_payment_service.read_all_groups().await?;
        Ok(groups
            .into_iter()
            .filter(|g| !g.is_locked)
            .map(group_to_candidate)
            .collect())
    }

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

    /// BSM-050 — The open procedures of a fund (BAS-112), oldest first: what
    /// a wire of a fund with no payment statement can settle.
    pub async fn get_open_procedures_of_fund(
        &self,
        fund_id: &str,
    ) -> Result<Vec<FundWireProcedureCandidate>, BankManualMatchError> {
        let open = self
            .procedure_service
            .find_open_by_fund_with_patient(fund_id)
            .await?;
        Ok(open
            .into_iter()
            .map(|p| FundWireProcedureCandidate {
                procedure_id: p.procedure_id,
                patient_name: p.patient_name.unwrap_or_default(),
                procedure_date: p.procedure_date.format("%Y-%m-%d").to_string(),
                billed_amount: p.billed_amount,
            })
            .collect())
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
                transfer_date.clone(),
                total_amount,
                BankEntryType::FundWire,
                bank_account_id,
            )
            .await?;
        let transfer_id = transfer.id.clone();

        // BSM-051 — the group as BAS-115 maps it, born Active then settled.
        let group =
            FundPaymentGroup::new(fund_id, transfer_date, total_amount, procedure_ids.clone())?;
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

        let linked_count = procedure_ids.len();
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

    /// BSM-040 — Delete a bank entry and revert all it settled in one
    /// transaction (ADR-003), then notify through the owning services.
    async fn delete_entry(&self, deletion: BankEntryDeletion) -> Result<(), BankManualMatchError> {
        let procedures_changed = !deletion.procedures.is_empty();
        let groups_changed = !deletion.group_statuses.is_empty();
        delete_bank_entry(self.bank_entry_writes.as_ref(), deletion)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "delete_entry: unit of work failed");
                BankError::DatabaseError
            })?;
        self.bank_transfer_service.notify_transfers_updated();
        if procedures_changed {
            self.procedure_service.notify_procedures_updated();
        }
        if groups_changed {
            self.fund_payment_service.notify_group_updated();
        }
        Ok(())
    }

    // ======================================================================
    // Direct payments (CHECK / CREDIT_CARD / CASH)
    // ======================================================================

    /// R14 — Return procedures with status CREATED and procedure_date in
    /// [payment_date - WINDOW_DAYS, payment_date].
    pub async fn get_eligible_procedures_for_direct_payment(
        &self,
        payment_date: &str,
    ) -> Result<Vec<DirectPaymentProcedureCandidate>, BankManualMatchError> {
        let date = parse_date(payment_date)?;
        let date_min = date - chrono::Duration::days(WINDOW_DAYS);

        let procedures = self
            .procedure_service
            .find_created_in_date_range(date_min, date)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "get_eligible_procedures_for_direct_payment: find_created_in_date_range failed");
                ProcedureError::DatabaseError
            })?;

        Ok(procedures.into_iter().map(procedure_to_candidate).collect())
    }

    /// R20 — All CREATED procedures, no date constraint (expanded search).
    /// Returns all procedures with status Created, sorted by procedure_date DESC.
    pub async fn get_all_eligible_procedures_for_direct_payment(
        &self,
    ) -> Result<Vec<DirectPaymentProcedureCandidate>, BankManualMatchError> {
        let procedures = self
            .procedure_service
            .find_created_in_date_range(all_dates_min(), all_dates_max())
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "get_all_eligible_procedures_for_direct_payment: find_created_in_date_range failed");
                ProcedureError::DatabaseError
            })?;

        Ok(procedures.into_iter().map(procedure_to_candidate).collect())
    }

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
        let linked_count = procedure_ids.len();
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

    // ======================================================================
    // Read helpers (for the frontend to display linked entities)
    // ======================================================================

    /// BSM-060 — every fund's wire with the number of groups it settles, 0 included,
    /// in the order the bank context reads them.
    pub async fn get_fund_wires(&self) -> Result<Vec<FundWireSettlement>, BankManualMatchError> {
        let wires = self.bank_transfer_service.read_all_transfers().await?;
        let counts: std::collections::HashMap<String, u32> = self
            .transfer_link_repo
            .count_fund_groups_per_transfer()
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "get_fund_wires: repository failed");
                BankError::DatabaseError
            })?
            .into_iter()
            .collect();
        Ok(wires
            .into_iter()
            .filter(|wire| wire.transfer_type == BankEntryType::FundWire)
            .map(|wire| FundWireSettlement {
                settled_group_count: counts.get(&wire.id).copied().unwrap_or(0),
                wire,
            })
            .collect())
    }

    pub async fn get_transfer_fund_group_ids(
        &self,
        transfer_id: &str,
    ) -> Result<Vec<String>, BankManualMatchError> {
        let ids = self
            .transfer_link_repo
            .get_fund_group_ids(transfer_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "get_transfer_fund_group_ids: repository failed");
                BankError::DatabaseError
            })?;
        Ok(ids)
    }

    pub async fn get_transfer_procedure_ids(
        &self,
        transfer_id: &str,
    ) -> Result<Vec<String>, BankManualMatchError> {
        let ids = self
            .transfer_link_repo
            .get_procedure_ids(transfer_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "get_transfer_procedure_ids: repository failed");
                BankError::DatabaseError
            })?;
        Ok(ids)
    }

    /// R21 — Fetch fund group candidates by IDs for the edit modal.
    /// Groups are BankPaid at this point and won't appear in get_unsettled_fund_groups.
    pub async fn get_fund_groups_by_ids(
        &self,
        group_ids: Vec<String>,
    ) -> Result<Vec<FundGroupCandidate>, BankManualMatchError> {
        let mut candidates = Vec::new();
        for group_id in &group_ids {
            let group = self.fund_payment_service.read_group(group_id).await?;
            match group {
                Some(group) => candidates.push(group_to_candidate(group)),
                None => {
                    tracing::warn!(target: BACKEND, "Fund group not found for edit pre-fill: {}", group_id)
                }
            }
        }
        Ok(candidates)
    }

    /// R21 — Fetch procedure candidates by IDs for the edit modal.
    /// Procedures are DirectlyPaid at this point and won't appear in get_eligible_procedures_for_direct_payment.
    pub async fn get_procedures_by_ids(
        &self,
        procedure_ids: Vec<String>,
    ) -> Result<Vec<DirectPaymentProcedureCandidate>, BankManualMatchError> {
        let procedures = self
            .procedure_service
            .read_procedures_by_ids(procedure_ids)
            .await?;
        Ok(procedures.into_iter().map(procedure_to_candidate).collect())
    }

    // ======================================================================
    // Private helpers
    // ======================================================================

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

// ======================================================================
// Pure conversion helpers (testable)
// ======================================================================

/// R8 — A procedure of a reverted group: Stage 2 (payment_method and
/// confirmed_payment_date) cleared; fund_reconciliation_date and paid_amount stay.
/// An `Overpaid` procedure is left as it is (owner, #602).
fn reverted_from_fund(mut p: Procedure) -> Procedure {
    if p.payment_status == ProcedureStatus::Overpaid {
        return p;
    }
    p.payment_status = match p.payment_status {
        ProcedureStatus::FundPaid => ProcedureStatus::Reconciled,
        ProcedureStatus::PartiallyFundPaid => ProcedureStatus::PartiallyReconciled,
        other => other, // Unexpected — leave as-is
    };
    p.revert_fund_payment()
}

fn parse_date(s: &str) -> Result<NaiveDate, BankError> {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").map_err(|_| BankError::InvalidTransferDateFormat)
}

fn group_to_candidate(g: FundPaymentGroup) -> FundGroupCandidate {
    FundGroupCandidate {
        group_id: g.id,
        fund_id: g.fund_id,
        payment_date: g.payment_date.format("%Y-%m-%d").to_string(),
        total_amount: g.total_amount,
    }
}

fn procedure_to_candidate(p: Procedure) -> DirectPaymentProcedureCandidate {
    DirectPaymentProcedureCandidate {
        procedure_id: p.id,
        patient_id: p.patient_id,
        procedure_date: p.procedure_date.format("%Y-%m-%d").to_string(),
        billed_amount: p.billed_amount,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_window_days_boundary() {
        let transfer_date = NaiveDate::from_ymd_opt(2026, 3, 15).unwrap();
        let date_min = transfer_date - chrono::Duration::days(WINDOW_DAYS);
        // A group on March 8 is exactly 7 days before March 15 → eligible
        let group_date_boundary = NaiveDate::from_ymd_opt(2026, 3, 8).unwrap();
        // A group on March 7 is 8 days before → NOT eligible
        let group_date_out = NaiveDate::from_ymd_opt(2026, 3, 7).unwrap();

        assert!(group_date_boundary >= date_min);
        assert!(group_date_out < date_min);
    }

    // ======================================================================
    // Integration tests (in-memory SQLite + real migrations)
    // ======================================================================

    use std::sync::Arc;

    use sqlx::sqlite::SqlitePoolOptions;
    use sqlx::SqlitePool;
    use uuid::Uuid;

    use crate::context::bank::{
        BankAccount, BankAccountRepository, BankEntryService, BankEntryType,
        SqliteBankAccountRepository, SqliteBankEntryLinkRepository, SqliteBankEntryRepository,
        CARD_ACCOUNT_ID, CASH_ACCOUNT_ID, CHECK_ACCOUNT_ID,
    };
    use crate::context::fund::{
        FundPaymentGroupStatus, FundPaymentService, SqliteFundPaymentRepository,
    };
    use crate::context::procedure::{ProcedureService, ProcedureStatus, SqliteProcedureRepository};
    use crate::shared::event_bus::EventBus;
    use crate::shared::uow::SqlxTransactionManager;

    async fn setup_db() -> SqlitePool {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .expect("Failed to connect");
        sqlx::migrate!("./migrations")
            .run(&pool)
            .await
            .expect("Migrations failed");
        SqliteBankAccountRepository::new(pool.clone())
            .create_account(
                BankAccount::with_id("bank-acc".to_string(), "Bank".to_string(), None)
                    .expect("a valid account"),
            )
            .await
            .expect("seed the bank account");
        pool
    }

    /// Build orchestrator + hold service handles for post-condition queries.
    fn make_components(
        pool: &SqlitePool,
    ) -> (
        BankManualMatchOrchestrator,
        Arc<FundPaymentService>,
        Arc<ProcedureService>,
    ) {
        let event_bus = Arc::new(EventBus::new());
        let fund_svc = Arc::new(FundPaymentService::new(
            Arc::new(SqliteFundPaymentRepository::new(pool.clone())),
            event_bus.clone(),
        ));
        let proc_svc = Arc::new(ProcedureService::new(
            Arc::new(SqliteProcedureRepository::new(pool.clone())),
            event_bus.clone(),
        ));
        let bank_svc = Arc::new(BankEntryService::new(
            Arc::new(SqliteBankEntryRepository::new(pool.clone())),
            Arc::new(SqliteBankAccountRepository::new(pool.clone())),
            event_bus.clone(),
        ));
        let link_repo = Arc::new(SqliteBankEntryLinkRepository::new(pool.clone()));
        let orchestrator = BankManualMatchOrchestrator::new(
            bank_svc,
            link_repo,
            fund_svc.clone(),
            proc_svc.clone(),
            Arc::new(SqlxTransactionManager::new(pool.clone())),
        );
        (orchestrator, fund_svc, proc_svc)
    }

    /// Seed patient, fund, and procedure_type; returns (patient_id, fund_id, proc_type_id).
    async fn seed_base(pool: &SqlitePool) -> (String, String, String) {
        let patient_id = Uuid::new_v4().to_string();
        let fund_id = Uuid::new_v4().to_string();
        let proc_type_id = Uuid::new_v4().to_string();

        sqlx::query("INSERT INTO patient (id, is_anonymous) VALUES (?, 0)")
            .bind(&patient_id)
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO fund (id, fund_identifier, name) VALUES (?, 'CPAM93', 'CPAM 93')")
            .bind(&fund_id)
            .execute(pool)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO procedure_type (id, name, default_amount) VALUES (?, 'Consultation', 100000)",
        )
        .bind(&proc_type_id)
        .execute(pool)
        .await
        .unwrap();

        (patient_id, fund_id, proc_type_id)
    }

    async fn seed_procedure(
        pool: &SqlitePool,
        patient_id: &str,
        proc_type_id: &str,
        procedure_date: &str,
        status: &str,
        amount: i64,
    ) -> String {
        let proc_id = Uuid::new_v4().to_string();
        sqlx::query(
            r#"INSERT INTO "procedure" (id, patient_id, procedure_type_id, procedure_date,
               billed_amount, payment_status) VALUES (?, ?, ?, ?, ?, ?)"#,
        )
        .bind(&proc_id)
        .bind(patient_id)
        .bind(proc_type_id)
        .bind(procedure_date)
        .bind(amount)
        .bind(status)
        .execute(pool)
        .await
        .unwrap();
        proc_id
    }

    async fn seed_fund_group(
        pool: &SqlitePool,
        fund_id: &str,
        payment_date: &str,
        total_amount: i64,
        proc_ids: &[String],
        status: &str,
    ) -> String {
        let group_id = Uuid::new_v4().to_string();
        sqlx::query(
            "INSERT INTO fund_payment_group (id, fund_id, payment_date, total_amount, status)
             VALUES (?, ?, ?, ?, ?)",
        )
        .bind(&group_id)
        .bind(fund_id)
        .bind(payment_date)
        .bind(total_amount)
        .bind(status)
        .execute(pool)
        .await
        .unwrap();

        for proc_id in proc_ids {
            let line_id = Uuid::new_v4().to_string();
            sqlx::query(
                "INSERT INTO fund_payment_line (id, fund_payment_group_id, procedure_id)
                 VALUES (?, ?, ?)",
            )
            .bind(&line_id)
            .bind(&group_id)
            .bind(proc_id)
            .execute(pool)
            .await
            .unwrap();
        }

        group_id
    }

    /// R6 — Only Active groups within the 7-day window are returned.
    #[tokio::test]
    async fn test_get_unsettled_fund_groups_respects_7_day_window() -> anyhow::Result<()> {
        let pool = setup_db().await;
        let (patient_id, fund_id, proc_type_id) = seed_base(&pool).await;
        let (orchestrator, _, _) = make_components(&pool);

        // Exactly at the window boundary (7 days before 2026-03-15) → included
        let p1 = seed_procedure(
            &pool,
            &patient_id,
            &proc_type_id,
            "2026-03-08",
            "RECONCILIATED",
            100_000,
        )
        .await;
        let group_in =
            seed_fund_group(&pool, &fund_id, "2026-03-08", 100_000, &[p1], "ACTIVE").await;

        // One day outside the window (8 days before) → excluded
        let p2 = seed_procedure(
            &pool,
            &patient_id,
            &proc_type_id,
            "2026-03-07",
            "RECONCILIATED",
            100_000,
        )
        .await;
        let group_out =
            seed_fund_group(&pool, &fund_id, "2026-03-07", 100_000, &[p2], "ACTIVE").await;

        // Within window but already BankPaid (locked) → excluded
        let p3 = seed_procedure(
            &pool,
            &patient_id,
            &proc_type_id,
            "2026-03-12",
            "FUND_PAYED",
            100_000,
        )
        .await;
        let group_locked =
            seed_fund_group(&pool, &fund_id, "2026-03-12", 100_000, &[p3], "BANK_PAYED").await;

        let candidates = orchestrator.get_unsettled_fund_groups("2026-03-15").await?;
        let ids: Vec<&str> = candidates.iter().map(|c| c.group_id.as_str()).collect();

        assert_eq!(candidates.len(), 1, "Only one group should be returned");
        assert!(
            ids.contains(&group_in.as_str()),
            "Group at boundary should be included"
        );
        assert!(
            !ids.contains(&group_out.as_str()),
            "Group outside window should be excluded"
        );
        assert!(
            !ids.contains(&group_locked.as_str()),
            "BankPaid group should be excluded"
        );

        Ok(())
    }

    /// R7 — Creating a FUND transfer marks the group BankPaid and procedures FundPaid.
    #[tokio::test]
    async fn test_create_fund_transfer_sets_bank_payed_status() -> anyhow::Result<()> {
        let pool = setup_db().await;
        let (patient_id, fund_id, proc_type_id) = seed_base(&pool).await;
        let (orchestrator, fund_svc, proc_svc) = make_components(&pool);

        let proc_id = seed_procedure(
            &pool,
            &patient_id,
            &proc_type_id,
            "2026-03-10",
            "RECONCILIATED",
            150_000,
        )
        .await;
        let group_id = seed_fund_group(
            &pool,
            &fund_id,
            "2026-03-10",
            150_000,
            std::slice::from_ref(&proc_id),
            "ACTIVE",
        )
        .await;

        let result = orchestrator
            .create_fund_transfer(
                "bank-acc".to_string(),
                "2026-03-15".to_string(),
                vec![group_id.clone()],
            )
            .await?;

        assert_eq!(result.linked_count, 1);

        let group = fund_svc.read_group(&group_id).await?.unwrap();
        assert_eq!(group.status, FundPaymentGroupStatus::BankPaid);
        assert!(group.is_locked);

        let procedure = proc_svc.read_procedure(&proc_id).await?.unwrap();
        assert_eq!(procedure.payment_status, ProcedureStatus::FundPaid);
        assert_eq!(
            procedure.confirmed_payment_date,
            NaiveDate::from_ymd_opt(2026, 3, 15)
        );

        Ok(())
    }

    /// R8 — Deleting a FUND transfer reverts the group to Active and procedures to Reconciled.
    #[tokio::test]
    async fn test_delete_fund_transfer_reverts_group_to_active() -> anyhow::Result<()> {
        let pool = setup_db().await;
        let (patient_id, fund_id, proc_type_id) = seed_base(&pool).await;
        let (orchestrator, fund_svc, proc_svc) = make_components(&pool);

        let proc_id = seed_procedure(
            &pool,
            &patient_id,
            &proc_type_id,
            "2026-03-10",
            "RECONCILIATED",
            150_000,
        )
        .await;
        let group_id = seed_fund_group(
            &pool,
            &fund_id,
            "2026-03-10",
            150_000,
            std::slice::from_ref(&proc_id),
            "ACTIVE",
        )
        .await;

        let result = orchestrator
            .create_fund_transfer(
                "bank-acc".to_string(),
                "2026-03-15".to_string(),
                vec![group_id.clone()],
            )
            .await?;

        orchestrator
            .delete_fund_transfer(result.transfer_id)
            .await?;

        let group = fund_svc.read_group(&group_id).await?.unwrap();
        assert_eq!(group.status, FundPaymentGroupStatus::Active);
        assert!(!group.is_locked);

        let procedure = proc_svc.read_procedure(&proc_id).await?.unwrap();
        assert_eq!(procedure.payment_status, ProcedureStatus::Reconciled);

        Ok(())
    }

    /// R9 — Updating a FUND transfer reverts old groups and applies new ones.
    #[tokio::test]
    async fn test_update_fund_transfer_swaps_groups() -> anyhow::Result<()> {
        let pool = setup_db().await;
        let (patient_id, fund_id, proc_type_id) = seed_base(&pool).await;
        let (orchestrator, fund_svc, proc_svc) = make_components(&pool);

        let p1 = seed_procedure(
            &pool,
            &patient_id,
            &proc_type_id,
            "2026-03-10",
            "RECONCILIATED",
            100_000,
        )
        .await;
        let group_a = seed_fund_group(
            &pool,
            &fund_id,
            "2026-03-10",
            100_000,
            std::slice::from_ref(&p1),
            "ACTIVE",
        )
        .await;

        let p2 = seed_procedure(
            &pool,
            &patient_id,
            &proc_type_id,
            "2026-03-12",
            "RECONCILIATED",
            200_000,
        )
        .await;
        let group_b = seed_fund_group(
            &pool,
            &fund_id,
            "2026-03-12",
            200_000,
            std::slice::from_ref(&p2),
            "ACTIVE",
        )
        .await;

        let create_result = orchestrator
            .create_fund_transfer(
                "bank-acc".to_string(),
                "2026-03-15".to_string(),
                vec![group_a.clone()],
            )
            .await?;

        orchestrator
            .update_fund_transfer(
                create_result.transfer_id,
                "2026-03-16".to_string(),
                vec![group_b.clone()],
            )
            .await?;

        let ga = fund_svc.read_group(&group_a).await?.unwrap();
        assert_eq!(
            ga.status,
            FundPaymentGroupStatus::Active,
            "Old group should revert to Active"
        );

        let gb = fund_svc.read_group(&group_b).await?.unwrap();
        assert_eq!(
            gb.status,
            FundPaymentGroupStatus::BankPaid,
            "New group should be BankPaid"
        );

        let proc1 = proc_svc.read_procedure(&p1).await?.unwrap();
        assert_eq!(
            proc1.payment_status,
            ProcedureStatus::Reconciled,
            "Old group procedure should revert"
        );

        let proc2 = proc_svc.read_procedure(&p2).await?.unwrap();
        assert_eq!(
            proc2.payment_status,
            ProcedureStatus::FundPaid,
            "New group procedure should be FundPaid"
        );

        Ok(())
    }

    /// R15 — Creating a direct transfer sets procedures to DirectlyPaid.
    #[tokio::test]
    async fn test_create_direct_transfer_sets_directly_payed() -> anyhow::Result<()> {
        let pool = setup_db().await;
        let (patient_id, _, proc_type_id) = seed_base(&pool).await;
        let (orchestrator, _, proc_svc) = make_components(&pool);

        let proc_id = seed_procedure(
            &pool,
            &patient_id,
            &proc_type_id,
            "2026-03-10",
            "CREATED",
            120_000,
        )
        .await;

        let result = orchestrator
            .create_direct_transfer(
                "cash-account-default".to_string(),
                "2026-03-15".to_string(),
                BankEntryType::PatientCheck,
                vec![proc_id.clone()],
            )
            .await?;

        assert_eq!(result.linked_count, 1);

        let procedure = proc_svc.read_procedure(&proc_id).await?.unwrap();
        assert_eq!(procedure.payment_status, ProcedureStatus::DirectlyPaid);
        assert_eq!(
            procedure.confirmed_payment_date,
            NaiveDate::from_ymd_opt(2026, 3, 15)
        );

        Ok(())
    }

    /// BSM-026, BAC-056 (tickets #455, #518) — a direct payment lands on its type's technical
    /// account, whatever account it is sent: none, another one, or an unknown one.
    #[tokio::test]
    async fn test_create_direct_transfer_sent_another_account_stores_its_technical_account(
    ) -> anyhow::Result<()> {
        let pool = setup_db().await;
        let (patient_id, _, proc_type_id) = seed_base(&pool).await;
        let (orchestrator, _, _) = make_components(&pool);
        sqlx::query("INSERT INTO bank_account (id, name) VALUES ('acc-other', 'Other bank')")
            .execute(&pool)
            .await?;

        let placements = [
            (BankEntryType::PatientCash, CASH_ACCOUNT_ID),
            (BankEntryType::PatientCheck, CHECK_ACCOUNT_ID),
            (BankEntryType::PatientCreditCard, CARD_ACCOUNT_ID),
        ];
        for (sent, (entry_type, technical)) in ["", "acc-other", "acc-unknown"]
            .into_iter()
            .flat_map(|sent| placements.map(|placement| (sent, placement)))
        {
            let proc_id = seed_procedure(
                &pool,
                &patient_id,
                &proc_type_id,
                "2026-03-10",
                "CREATED",
                120_000,
            )
            .await;

            let result = orchestrator
                .create_direct_transfer(
                    sent.to_string(),
                    "2026-03-15".to_string(),
                    entry_type,
                    vec![proc_id],
                )
                .await?;

            let stored: String =
                sqlx::query_scalar("SELECT bank_account_id FROM bank_transfer WHERE id = ?")
                    .bind(&result.transfer_id)
                    .fetch_one(&pool)
                    .await?;
            assert_eq!(stored, technical, "{entry_type:?} sent {sent}");
        }

        Ok(())
    }

    /// R16 — Deleting a direct transfer reverts procedures to Created.
    #[tokio::test]
    async fn test_delete_direct_transfer_reverts_procedures_to_created() -> anyhow::Result<()> {
        let pool = setup_db().await;
        let (patient_id, _, proc_type_id) = seed_base(&pool).await;
        let (orchestrator, _, proc_svc) = make_components(&pool);

        let proc_id = seed_procedure(
            &pool,
            &patient_id,
            &proc_type_id,
            "2026-03-10",
            "CREATED",
            120_000,
        )
        .await;

        let result = orchestrator
            .create_direct_transfer(
                "cash-account-default".to_string(),
                "2026-03-15".to_string(),
                BankEntryType::PatientCheck,
                vec![proc_id.clone()],
            )
            .await?;

        orchestrator
            .delete_direct_transfer(result.transfer_id)
            .await?;

        let procedure = proc_svc.read_procedure(&proc_id).await?.unwrap();
        assert_eq!(procedure.payment_status, ProcedureStatus::Created);
        // R16 — the payment method, date and amount are cleared.
        assert_eq!(procedure.payment_method, PaymentMethod::None);
        assert_eq!(procedure.confirmed_payment_date, None);
        assert_eq!(procedure.paid_amount, None);

        Ok(())
    }

    /// R18/R19 — Updating a direct transfer reverts old procedures (R19) and applies new ones (R18).
    #[tokio::test]
    async fn test_update_direct_transfer_swaps_procedures() -> anyhow::Result<()> {
        let pool = setup_db().await;
        let (patient_id, _, proc_type_id) = seed_base(&pool).await;
        let (orchestrator, _, proc_svc) = make_components(&pool);

        // Procedure A — initially linked to the transfer
        let proc_a = seed_procedure(
            &pool,
            &patient_id,
            &proc_type_id,
            "2026-03-10",
            "CREATED",
            100_000,
        )
        .await;

        // Procedure B — will replace A after the update
        let proc_b = seed_procedure(
            &pool,
            &patient_id,
            &proc_type_id,
            "2026-03-12",
            "CREATED",
            200_000,
        )
        .await;

        let create_result = orchestrator
            .create_direct_transfer(
                "cash-account-default".to_string(),
                "2026-03-15".to_string(),
                BankEntryType::PatientCheck,
                vec![proc_a.clone()],
            )
            .await?;

        // Update: swap proc_a → proc_b, change date
        orchestrator
            .update_direct_transfer(
                create_result.transfer_id,
                "2026-03-16".to_string(),
                vec![proc_b.clone()],
            )
            .await?;

        // R19 — old procedure reverts to Created
        let pa = proc_svc.read_procedure(&proc_a).await?.unwrap();
        assert_eq!(
            pa.payment_status,
            ProcedureStatus::Created,
            "Old procedure should revert to Created"
        );
        assert!(
            pa.confirmed_payment_date.is_none(),
            "Old procedure payment date should be cleared"
        );

        // R18 — new procedure is DirectlyPaid with new date
        let pb = proc_svc.read_procedure(&proc_b).await?.unwrap();
        assert_eq!(
            pb.payment_status,
            ProcedureStatus::DirectlyPaid,
            "New procedure should be DirectlyPaid"
        );
        assert_eq!(
            pb.confirmed_payment_date,
            NaiveDate::from_ymd_opt(2026, 3, 16),
            "New procedure date should match new transfer date"
        );

        Ok(())
    }

    /// R21 — get_fund_groups_by_ids returns FundGroupCandidate for BankPaid groups.
    #[tokio::test]
    async fn test_get_fund_groups_by_ids_returns_candidate_for_bank_payed_group(
    ) -> anyhow::Result<()> {
        let pool = setup_db().await;
        let (patient_id, fund_id, proc_type_id) = seed_base(&pool).await;
        let (orchestrator, _, _) = make_components(&pool);

        let proc_id = seed_procedure(
            &pool,
            &patient_id,
            &proc_type_id,
            "2026-03-10",
            "FUND_PAYED",
            150_000,
        )
        .await;

        // Seed the group already in BankPaid state (as it would be after a FUND transfer).
        let group_id: String = seed_fund_group(
            &pool,
            &fund_id,
            "2026-03-10",
            150_000,
            std::slice::from_ref(&proc_id),
            "BANK_PAYED",
        )
        .await;

        let candidates = orchestrator
            .get_fund_groups_by_ids(vec![group_id.clone()])
            .await?;

        assert_eq!(
            candidates.len(),
            1,
            "Exactly one candidate should be returned"
        );

        let candidate = &candidates[0];
        assert_eq!(candidate.group_id, group_id);
        assert_eq!(candidate.fund_id, fund_id);
        assert_eq!(candidate.payment_date, "2026-03-10");
        assert_eq!(candidate.total_amount, 150_000);

        Ok(())
    }

    /// R21 — get_fund_groups_by_ids silently skips unknown group IDs.
    #[tokio::test]
    async fn test_get_fund_groups_by_ids_skips_unknown_ids() -> anyhow::Result<()> {
        let pool = setup_db().await;
        let (orchestrator, _, _) = make_components(&pool);

        let candidates = orchestrator
            .get_fund_groups_by_ids(vec!["non-existent-id".to_string()])
            .await?;

        assert!(
            candidates.is_empty(),
            "Unknown group IDs should be silently skipped"
        );

        Ok(())
    }

    /// R21 — get_procedures_by_ids returns DirectPaymentProcedureCandidate for DirectlyPaid procedures.
    #[tokio::test]
    async fn test_get_procedures_by_ids_returns_candidate_for_directly_payed_procedure(
    ) -> anyhow::Result<()> {
        let pool = setup_db().await;
        let (patient_id, _, proc_type_id) = seed_base(&pool).await;
        let (orchestrator, _, proc_svc) = make_components(&pool);

        // Seed a procedure then create a direct transfer to put it into DirectlyPaid state.
        let proc_id: String = seed_procedure(
            &pool,
            &patient_id,
            &proc_type_id,
            "2026-03-10",
            "CREATED",
            120_000,
        )
        .await;

        orchestrator
            .create_direct_transfer(
                "cash-account-default".to_string(),
                "2026-03-12".to_string(),
                BankEntryType::PatientCheck,
                vec![proc_id.clone()],
            )
            .await?;

        let procedure = proc_svc.read_procedure(&proc_id).await?.unwrap();
        assert_eq!(procedure.payment_status, ProcedureStatus::DirectlyPaid);

        let candidates = orchestrator
            .get_procedures_by_ids(vec![proc_id.clone()])
            .await?;

        assert_eq!(
            candidates.len(),
            1,
            "Exactly one candidate should be returned"
        );

        let candidate = &candidates[0];
        assert_eq!(candidate.procedure_id, proc_id);
        assert_eq!(candidate.patient_id, patient_id);
        assert_eq!(candidate.procedure_date, "2026-03-10");
        assert_eq!(candidate.billed_amount, 120_000);

        Ok(())
    }

    /// R21 — get_procedures_by_ids returns an empty list for unknown IDs.
    #[tokio::test]
    async fn test_get_procedures_by_ids_returns_empty_for_unknown_ids() -> anyhow::Result<()> {
        let pool = setup_db().await;
        let (orchestrator, _, _) = make_components(&pool);

        let candidates = orchestrator
            .get_procedures_by_ids(vec!["non-existent-proc-id".to_string()])
            .await?;

        assert!(
            candidates.is_empty(),
            "Unknown procedure IDs should return empty list"
        );

        Ok(())
    }

    /// REF-080 — create_direct_transfer rejects FundOutgoingWire (refund-only variant).
    #[tokio::test]
    async fn test_ref_080_create_direct_transfer_rejects_fund_outgoing_wire() -> anyhow::Result<()>
    {
        let pool = setup_db().await;
        let (orchestrator, _, _) = make_components(&pool);

        let err = orchestrator
            .create_direct_transfer(
                "cash-account-default".to_string(),
                "2026-03-10".to_string(),
                BankEntryType::FundOutgoingWire,
                vec!["proc-x".to_string()],
            )
            .await
            .expect_err("FundOutgoingWire must be rejected by create_direct_transfer");

        // REF-080: the composite surfaces the bank-BC variant directly on the wire.
        assert!(matches!(
            err,
            BankManualMatchError::Bank(BankError::RefundOnlyVariantRejected)
        ));

        Ok(())
    }

    // ======================================================================
    // R4 — Immutable transfer type guards
    // ======================================================================

    /// R4 — update_fund_transfer rejects a direct (CHECK) transfer ID.
    #[tokio::test]
    async fn test_r4_update_fund_transfer_rejects_direct_transfer() -> anyhow::Result<()> {
        let pool = setup_db().await;
        let (patient_id, _, proc_type_id) = seed_base(&pool).await;
        let (orchestrator, _, _) = make_components(&pool);

        // Create a CHECK transfer via direct path
        let proc_id = seed_procedure(
            &pool,
            &patient_id,
            &proc_type_id,
            "2026-03-10",
            "CREATED",
            120_000,
        )
        .await;
        let result = orchestrator
            .create_direct_transfer(
                "cash-account-default".to_string(),
                "2026-03-10".to_string(),
                BankEntryType::PatientCheck,
                vec![proc_id],
            )
            .await?;

        // Attempt to update it as a FUND transfer — must fail
        let err = orchestrator
            .update_fund_transfer(
                result.transfer_id,
                "2026-03-11".to_string(),
                vec!["group-x".to_string()],
            )
            .await
            .expect_err("Expected error when calling update_fund_transfer on a CHECK transfer");

        assert!(matches!(
            err,
            BankManualMatchError::Task(BankManualMatchTask::WrongTransferType)
        ));

        Ok(())
    }

    /// R4 — update_direct_transfer rejects a FUND transfer ID.
    #[tokio::test]
    async fn test_r4_update_direct_transfer_rejects_fund_transfer() -> anyhow::Result<()> {
        let pool = setup_db().await;
        let (patient_id, fund_id, proc_type_id) = seed_base(&pool).await;
        let (orchestrator, _, _) = make_components(&pool);

        // Create a FUND transfer
        let proc_id = seed_procedure(
            &pool,
            &patient_id,
            &proc_type_id,
            "2026-03-10",
            "RECONCILIATED",
            150_000,
        )
        .await;
        let group_id = seed_fund_group(
            &pool,
            &fund_id,
            "2026-03-10",
            150_000,
            std::slice::from_ref(&proc_id),
            "ACTIVE",
        )
        .await;
        let result = orchestrator
            .create_fund_transfer(
                "bank-acc".to_string(),
                "2026-03-10".to_string(),
                vec![group_id],
            )
            .await?;

        // Attempt to update it as a direct transfer — must fail
        let err = orchestrator
            .update_direct_transfer(
                result.transfer_id,
                "2026-03-11".to_string(),
                vec!["proc-x".to_string()],
            )
            .await
            .expect_err("Expected error when calling update_direct_transfer on a FUND transfer");

        assert!(matches!(
            err,
            BankManualMatchError::Task(BankManualMatchTask::WrongTransferType)
        ));

        Ok(())
    }

    /// R4 — delete_fund_transfer rejects a direct (CHECK) transfer ID.
    #[tokio::test]
    async fn test_r4_delete_fund_transfer_rejects_direct_transfer() -> anyhow::Result<()> {
        let pool = setup_db().await;
        let (patient_id, _, proc_type_id) = seed_base(&pool).await;
        let (orchestrator, _, _) = make_components(&pool);

        let proc_id = seed_procedure(
            &pool,
            &patient_id,
            &proc_type_id,
            "2026-03-10",
            "CREATED",
            120_000,
        )
        .await;
        let result = orchestrator
            .create_direct_transfer(
                "cash-account-default".to_string(),
                "2026-03-10".to_string(),
                BankEntryType::PatientCheck,
                vec![proc_id],
            )
            .await?;

        let err = orchestrator
            .delete_fund_transfer(result.transfer_id)
            .await
            .expect_err("Expected error when calling delete_fund_transfer on a CHECK transfer");

        assert!(matches!(
            err,
            BankManualMatchError::Task(BankManualMatchTask::WrongTransferType)
        ));

        Ok(())
    }

    /// R4 — delete_direct_transfer rejects a FUND transfer ID.
    #[tokio::test]
    async fn test_r4_delete_direct_transfer_rejects_fund_transfer() -> anyhow::Result<()> {
        let pool = setup_db().await;
        let (patient_id, fund_id, proc_type_id) = seed_base(&pool).await;
        let (orchestrator, _, _) = make_components(&pool);

        let proc_id = seed_procedure(
            &pool,
            &patient_id,
            &proc_type_id,
            "2026-03-10",
            "RECONCILIATED",
            150_000,
        )
        .await;
        let group_id = seed_fund_group(
            &pool,
            &fund_id,
            "2026-03-10",
            150_000,
            std::slice::from_ref(&proc_id),
            "ACTIVE",
        )
        .await;
        let result = orchestrator
            .create_fund_transfer(
                "bank-acc".to_string(),
                "2026-03-10".to_string(),
                vec![group_id],
            )
            .await?;

        let err = orchestrator
            .delete_direct_transfer(result.transfer_id)
            .await
            .expect_err("Expected error when calling delete_direct_transfer on a FUND transfer");

        assert!(matches!(
            err,
            BankManualMatchError::Task(BankManualMatchTask::WrongTransferType)
        ));

        Ok(())
    }

    /// BSM-060 — every fund's wire is read with the groups it settles; one that settles
    /// none reads 0, and no other bank entry is listed.
    #[tokio::test]
    async fn test_bsm_060_every_fund_wire_is_read_with_the_groups_it_settles() -> anyhow::Result<()>
    {
        let pool = setup_db().await;
        let (patient_id, fund_id, proc_type_id) = seed_base(&pool).await;
        let (orchestrator, _, _) = make_components(&pool);
        let mut group_ids = Vec::new();
        for day in ["2026-03-09", "2026-03-10"] {
            let proc_id = seed_procedure(
                &pool,
                &patient_id,
                &proc_type_id,
                day,
                "RECONCILIATED",
                50_000,
            )
            .await;
            group_ids
                .push(seed_fund_group(&pool, &fund_id, day, 50_000, &[proc_id], "ACTIVE").await);
        }
        let settling = orchestrator
            .create_fund_transfer("bank-acc".to_string(), "2026-03-15".to_string(), group_ids)
            .await?;
        // A wire the #732 repair left with no group (BSM-038D).
        sqlx::query(
            "INSERT INTO bank_transfer (id, transfer_date, amount, transfer_type, bank_account_id)
             VALUES ('orphan-wire', '2026-03-16', 50000, 'FUND', 'bank-acc')",
        )
        .execute(&pool)
        .await?;
        let paid = seed_procedure(
            &pool,
            &patient_id,
            &proc_type_id,
            "2026-03-11",
            "CREATED",
            30_000,
        )
        .await;
        orchestrator
            .create_direct_transfer(
                "cash-account-default".to_string(),
                "2026-03-15".to_string(),
                BankEntryType::PatientCheck,
                vec![paid],
            )
            .await?;

        let wires = orchestrator.get_fund_wires().await?;

        // The latest wire first (2026-03-16), as `read_all_bank_transfers` orders them.
        let counts: Vec<(String, u32)> = wires
            .into_iter()
            .map(|w| (w.wire.id, w.settled_group_count))
            .collect();
        assert_eq!(
            counts,
            vec![("orphan-wire".to_string(), 0), (settling.transfer_id, 2)]
        );
        Ok(())
    }
}
