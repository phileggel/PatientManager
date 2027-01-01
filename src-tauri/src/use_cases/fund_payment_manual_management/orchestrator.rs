use serde::Serialize;
use specta::Type;
use std::collections::HashSet;
use std::sync::Arc;

use crate::context::fund::{
    FormReadings, FundError, FundPaymentGroup, FundPaymentService, FundService,
};
use crate::context::procedure::{Procedure, ProcedureService};
use crate::shared::logger::BACKEND;

use super::care_period::{care_periods, CarePeriod};
use super::error::{FundPaymentManualManagementError, FundPaymentManualManagementTask};
use super::holding;
use super::uow::{ManualFundPaymentOperation, ManualFundPaymentTransactionManager};

/// What an edit of a fund payment group did (FPM-300B).
#[derive(Debug, Clone, Serialize, Type)]
#[serde(tag = "outcome")]
pub enum FundPaymentGroupEdit {
    /// The group was written.
    Updated { group: FundPaymentGroup },
    /// The date and the procedures equal the stored ones: nothing written.
    Unchanged,
}

/// Orchestrator for manual CRUD on fund payment groups (FundPaymentManager page)
///
/// Creating, editing and deleting a group write the group and its procedures on
/// one unit of work (ADR-003); the services publish once it has committed.
/// Sibling to `FundPaymentReconciliationOrchestrator` (the PDF-driven flow).
pub struct FundPaymentManualManagementOrchestrator {
    procedure_service: Arc<ProcedureService>,
    fund_service: Arc<FundService>,
    fund_payment_service: Arc<FundPaymentService>,
    transactions: Arc<dyn ManualFundPaymentTransactionManager>,
}

impl FundPaymentManualManagementOrchestrator {
    pub fn new(
        procedure_service: Arc<ProcedureService>,
        fund_service: Arc<FundService>,
        fund_payment_service: Arc<FundPaymentService>,
        transactions: Arc<dyn ManualFundPaymentTransactionManager>,
    ) -> Self {
        Self {
            procedure_service,
            fund_service,
            fund_payment_service,
            transactions,
        }
    }

    /// Create a group of the selected procedures (FPM-200, FPM-120, FPM-320).
    pub async fn create_group(
        &self,
        fund_id: String,
        payment_date: String,
        procedure_ids: Vec<String>,
    ) -> Result<FundPaymentGroup, FundPaymentManualManagementError> {
        tracing::info!(
            target: BACKEND,
            fund_id = %fund_id,
            payment_date = %payment_date,
            procedure_count = procedure_ids.len(),
            "Creating manual fund payment group"
        );

        let fund_unknown =
            !fund_id.trim().is_empty() && self.fund_service.read_fund(&fund_id).await?.is_none();
        let procedures = self
            .procedure_service
            .read_procedures_by_ids(procedure_ids.clone())
            .await?;
        // FPM-121 — no fund to compare: the procedures' fund is not judged.
        let fund = (!fund_id.trim().is_empty() && !fund_unknown).then_some(fund_id.as_str());
        let read = FormReadings {
            fund_unknown,
            procedures_refused: holding::refuses(&procedure_ids, |_| true, &procedures, fund),
        };
        // FPM-200, FPM-120 — every refusal at once; the date stored in full.
        let date =
            FundPaymentGroup::read_form(Some(&fund_id), &payment_date, procedure_ids.len(), read)?;

        let total_amount = holding::total_of_new(&procedures);
        let group = FundPaymentGroup::new(fund_id, date, total_amount, procedure_ids)?;
        let reconciled: Vec<Procedure> = (procedures.into_iter())
            .map(|p| p.reconcile_with_fund_payment(date))
            .collect();

        let written = group.clone();
        self.run(Box::new(move |uow| {
            Box::pin(async move {
                uow.create_group(&written).await?;
                uow.update_procedures(&reconciled).await
            })
        }))
        .await?;
        tracing::info!(target: BACKEND, group_id = %group.id, "Manual fund payment group created");
        self.publish();
        Ok(group)
    }

    /// Edit a group's date and procedures (FPM-210, FPM-300A, FPM-120, FPM-300B, FPM-310,
    /// FPM-320, FPM-321, FPM-330).
    pub async fn update_group(
        &self,
        group_id: String,
        payment_date: String,
        new_procedure_ids: Vec<String>,
    ) -> Result<FundPaymentGroupEdit, FundPaymentManualManagementError> {
        tracing::info!(
            target: BACKEND,
            group_id = %group_id,
            payment_date = %payment_date,
            procedure_count = new_procedure_ids.len(),
            "Updating manual fund payment group"
        );

        let group = self.read_group(&group_id).await?;
        let kept: HashSet<String> = group.lines.iter().map(|l| l.procedure_id.clone()).collect();
        let procedures = self.read_procedures(&group, &new_procedure_ids).await?;
        let read = FormReadings {
            fund_unknown: false,
            procedures_refused: holding::refuses(
                &new_procedure_ids,
                |id| !kept.contains(id),
                &procedures,
                Some(&group.fund_id),
            ),
        };
        // FPM-300A, FPM-120 — every refusal at once; an edit keeps its fund (FPM-300).
        let date = FundPaymentGroup::read_form(None, &payment_date, new_procedure_ids.len(), read)?;
        let in_group: Vec<&Procedure> =
            procedures.iter().filter(|p| kept.contains(&p.id)).collect();
        ensure_changeable(&group, &in_group)?;

        // FPM-300B — nothing written, no event published.
        if group.is_unchanged_by(date, &new_procedure_ids) {
            tracing::info!(target: BACKEND, group_id = %group_id, "Fund payment group edit changes nothing");
            return Ok(FundPaymentGroupEdit::Unchanged);
        }

        let staying: HashSet<String> = new_procedure_ids.iter().cloned().collect();
        let total_amount = holding::total_after(&group, &procedures, &staying);
        let edited = group.edit(date, new_procedure_ids, total_amount)?;
        let changed: Vec<Procedure> = (procedures.into_iter())
            .filter_map(|p| match (kept.contains(&p.id), staying.contains(&p.id)) {
                (true, false) => Some(holding::released(p)),
                (false, true) => Some(p.reconcile_with_fund_payment(date)),
                // FPM-321
                (true, true) => Some(p.with_fund_reconciliation_date(Some(date))),
                _ => None,
            })
            .collect();

        let written = edited.clone();
        self.run(Box::new(move |uow| {
            Box::pin(async move {
                uow.update_group(&written).await?;
                uow.update_procedures(&changed).await
            })
        }))
        .await?;
        tracing::info!(target: BACKEND, group_id = %group_id, "Manual fund payment group updated");
        self.publish();
        Ok(FundPaymentGroupEdit::Updated { group: edited })
    }

    /// FPM-560 — the total a group would have with these procedures, nothing written.
    pub async fn total_with(
        &self,
        group_id: &str,
        procedure_ids: Vec<String>,
    ) -> Result<i64, FundPaymentManualManagementError> {
        let group = self.read_group(group_id).await?;
        let procedures = self.read_procedures(&group, &procedure_ids).await?;
        let staying: HashSet<String> = procedure_ids.into_iter().collect();
        Ok(holding::total_after(&group, &procedures, &staying))
    }

    /// FPM-520 — the total a new group of these procedures would have, nothing written.
    pub async fn total_of_new(
        &self,
        procedure_ids: Vec<String>,
    ) -> Result<i64, FundPaymentManualManagementError> {
        let procedures = self
            .procedure_service
            .read_procedures_by_ids(procedure_ids)
            .await?;
        Ok(holding::total_of_new(&procedures))
    }

    /// FPM-361 — the care period of every group.
    pub async fn care_periods(&self) -> Result<Vec<CarePeriod>, FundPaymentManualManagementError> {
        let groups = self.fund_payment_service.read_all_groups().await?;
        let ids: HashSet<String> = (groups.iter())
            .flat_map(|group| &group.lines)
            .map(|line| line.procedure_id.clone())
            .collect();
        let procedures = self
            .procedure_service
            .read_procedures_by_ids(ids.into_iter().collect())
            .await?;
        Ok(care_periods(&groups, &procedures))
    }

    /// Delete a group, its procedures `Created` again (FPM-400); a refund's group
    /// is refused (REF-240), and so is a locked one (FPM-330, REF-257).
    pub async fn delete_group_with_cleanup(
        &self,
        group_id: &str,
    ) -> Result<(), FundPaymentManualManagementError> {
        tracing::info!(target: BACKEND, group_id = %group_id, "Deleting fund payment group with procedure cleanup");

        let group = self.read_group(group_id).await?;
        group.ensure_deletable()?;
        let ids = group.lines.iter().map(|l| l.procedure_id.clone()).collect();
        let procedures = self.procedure_service.read_procedures_by_ids(ids).await?;
        ensure_changeable(&group, &procedures.iter().collect::<Vec<_>>())?;

        let released: Vec<Procedure> = procedures.into_iter().map(holding::released).collect();
        let id = group_id.to_string();
        self.run(Box::new(move |uow| {
            Box::pin(async move {
                uow.update_procedures(&released).await?;
                uow.delete_group(&id).await
            })
        }))
        .await?;
        tracing::info!(target: BACKEND, group_id = %group_id, "Fund payment group deleted with procedure cleanup");
        self.publish();
        Ok(())
    }

    async fn read_group(
        &self,
        group_id: &str,
    ) -> Result<FundPaymentGroup, FundPaymentManualManagementError> {
        Ok(self
            .fund_payment_service
            .read_group(group_id)
            .await?
            .ok_or_else(|| FundError::PaymentGroupNotFound {
                fund_payment_group_id: group_id.to_string(),
            })?)
    }

    /// The procedures of a group, then those asked that it does not hold.
    async fn read_procedures(
        &self,
        group: &FundPaymentGroup,
        asked: &[String],
    ) -> Result<Vec<Procedure>, FundPaymentManualManagementError> {
        let mut ids: Vec<String> = group.lines.iter().map(|l| l.procedure_id.clone()).collect();
        let added: Vec<String> = (asked.iter())
            .filter(|id| !ids.contains(id))
            .cloned()
            .collect();
        ids.extend(added);
        Ok(self.procedure_service.read_procedures_by_ids(ids).await?)
    }

    async fn run(
        &self,
        operation: ManualFundPaymentOperation,
    ) -> Result<(), FundPaymentManualManagementError> {
        self.transactions.run(operation).await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "manual fund payment unit of work failed");
            FundError::DatabaseError.into()
        })
    }

    /// BE-20 — the services publish once the unit of work has committed.
    fn publish(&self) {
        self.procedure_service.notify_procedures_updated();
        self.fund_payment_service.notify_group_updated();
    }

    /// Returns the data needed to edit a fund payment group:
    /// - `current_procedures`: procedures currently in the group (Reconciled/PartiallyReconciled)
    /// - `available_procedures`: Created procedures the same fund is to pay, not already in the group
    ///
    /// Centralises the classification logic server-side so the frontend only handles display.
    pub async fn get_group_edit_data(
        &self,
        group_id: &str,
    ) -> Result<(Vec<Procedure>, Vec<Procedure>), FundPaymentManualManagementError> {
        tracing::debug!(target: BACKEND, group_id = %group_id, "Fetching fund payment group edit data");

        // Step 1: Fetch current procedures in the group
        let group = self.read_group(group_id).await?;

        let procedure_ids: Vec<String> =
            group.lines.iter().map(|l| l.procedure_id.clone()).collect();

        let current_procedures = self
            .procedure_service
            .read_procedures_by_ids(procedure_ids.clone())
            .await?;

        // Step 2: the Created procedures of the group's own fund, dated up to its
        // payment date (FPM-110, FPM-550)
        let current_ids: HashSet<String> = procedure_ids.into_iter().collect();

        let available_procedures: Vec<Procedure> = self
            .procedure_service
            .find_created_by_fund_before_date(&group.fund_id, group.payment_date)
            .await?
            .into_iter()
            .filter(|p| !current_ids.contains(&p.id))
            .collect();

        tracing::info!(
            target: BACKEND,
            group_id = %group_id,
            current_count = current_procedures.len(),
            available_count = available_procedures.len(),
            "Fund payment group edit data fetched"
        );

        Ok((current_procedures, available_procedures))
    }
}

/// FPM-330, FPM-340 — a bank-paid group is locked; REF-257 — nor is a group
/// changed while it holds an overpaid procedure or a refund: that is cancelled first.
fn ensure_changeable(
    group: &FundPaymentGroup,
    procedures: &[&Procedure],
) -> Result<(), FundPaymentManualManagementTask> {
    if group.is_locked {
        return Err(FundPaymentManualManagementTask::GroupLocked);
    }
    if procedures
        .iter()
        .any(|p| p.payment_status.holds_its_group())
    {
        return Err(FundPaymentManualManagementTask::GroupHoldsRefund);
    }
    Ok(())
}
