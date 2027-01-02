use super::candidates::{group_to_candidate, procedure_to_candidate};
use super::error::BankManualMatchError;
use super::orchestrator::{
    BankManualMatchOrchestrator, DirectPaymentProcedureCandidate, FundGroupCandidate,
    FundWireProcedureCandidate, FundWireSettlement,
};
use crate::context::bank::{BankEntryType, BankError};
use crate::BACKEND;

/// What is read of the bank entries, and of what they can settle.
impl BankManualMatchOrchestrator {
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
        let groups = self.fund_payment_service.read_groups(&group_ids).await?;
        let mut candidates = Vec::with_capacity(groups.len());
        for group_id in &group_ids {
            match groups.get(group_id) {
                Some(group) => candidates.push(group_to_candidate(group.clone())),
                None => {
                    tracing::warn!(target: BACKEND, %group_id, "Fund group not found for edit pre-fill")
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
}
