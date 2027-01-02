use std::collections::HashSet;
use std::sync::Arc;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::context::bank::{BankEntry, BankEntryLinkRepository, BankEntryService, BankError};
use crate::context::fund::FundPaymentService;
use crate::context::procedure::{ProcedureService, ReadPaymentMethod};

use super::error::BankManualMatchError;
use super::uow::{
    delete_bank_entry, write_bank_entry, BankEntryDeletion, BankEntryTransactionManager,
    BankEntryWrites,
};
use crate::{shared::domain::iso_date::read_iso_date, BACKEND};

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

/// A procedure candidate for a direct payment (R14, R20)
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct DirectPaymentProcedureCandidate {
    pub procedure_id: String,
    pub patient_id: String,
    pub fund_id: Option<String>,
    pub procedure_type_id: String,
    pub procedure_date: String,
    pub billed_amount: i64,
    /// The method it is read with (PRO-334).
    pub payment_method: ReadPaymentMethod,
    /// It waits for a check, a card payment or cash (BSM-074).
    pub awaits_direct_payment: bool,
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
pub(super) fn distinct(ids: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    ids.into_iter()
        .filter(|id| seen.insert(id.clone()))
        .collect()
}

/// Whether two selections hold the same ids, order and repeats aside
/// (BSM-031).
pub(super) fn same_selection(stored: &[String], sent: &[String]) -> bool {
    stored.iter().collect::<HashSet<_>>() == sent.iter().collect::<HashSet<_>>()
}

pub struct BankManualMatchOrchestrator {
    pub(super) bank_transfer_service: Arc<BankEntryService>,
    pub(super) transfer_link_repo: Arc<dyn BankEntryLinkRepository>,
    pub(super) fund_payment_service: Arc<FundPaymentService>,
    pub(super) procedure_service: Arc<ProcedureService>,
    pub(super) bank_entry_writes: Arc<dyn BankEntryTransactionManager>,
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
    pub(super) async fn write_entry(
        &self,
        writes: BankEntryWrites,
    ) -> Result<(), BankManualMatchError> {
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

    /// BSM-040 — Delete a bank entry and revert all it settled in one
    /// transaction (ADR-003), then notify through the owning services.
    pub(super) async fn delete_entry(
        &self,
        deletion: BankEntryDeletion,
    ) -> Result<(), BankManualMatchError> {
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
}

pub(super) fn parse_date(s: &str) -> Result<NaiveDate, BankError> {
    read_iso_date(s.trim()).ok_or(BankError::InvalidTransferDateFormat)
}
