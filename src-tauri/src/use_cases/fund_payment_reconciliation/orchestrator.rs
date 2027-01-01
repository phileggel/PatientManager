use chrono::NaiveDate;
use std::collections::HashMap;
use std::sync::Arc;

use super::dto::{AutoCorrection, FundPaymentGroupCandidate};
use super::error::{FundPaymentReconciliationError, FundPaymentReconciliationTask};
use super::uow::StatementValidationTransactionManager;
use super::validation_plan::{PlacedProcedure, ValidationPlan};
use crate::context::fund::{FundError, FundPaymentGroup, FundPaymentService, FundService};
use crate::context::patient::PatientService;
use crate::context::procedure::{Procedure, ProcedureService, ProcedureStatus};
use crate::shared::logger::BACKEND;

/// Statistics from correction processing
#[derive(Default, Debug)]
struct CorrectionStats {
    amount_corrections: usize,
    fund_corrections: usize,
    date_corrections: usize,
    dispute_corrections: usize,
    procedure_count: usize,
}

/// Refuse, before the first write, a batch holding a group that can never be
/// created. The rule and its error are the aggregate's
/// (`FundPaymentGroup::accepts_total`); it used to be met only when the groups
/// were built, after the corrections had been saved (FPA-075).
fn ensure_totals_are_positive(
    candidates: &[FundPaymentGroupCandidate],
) -> Result<(), FundPaymentReconciliationError> {
    if candidates
        .iter()
        .any(|c| !FundPaymentGroup::accepts_total(c.total_amount))
    {
        tracing::warn!(target: BACKEND, "Validation refused: a group total is not positive");
        return Err(FundError::TotalAmountNotPositive.into());
    }
    Ok(())
}

/// FPA-211: a procedure with a dispute staged takes no amount correction.
fn ensure_no_disputed_amount_corrected(
    auto_corrections: &[AutoCorrection],
) -> Result<(), FundPaymentReconciliationError> {
    use std::collections::HashSet;

    let disputed: HashSet<&str> = auto_corrections
        .iter()
        .filter_map(|correction| match correction {
            AutoCorrection::DisputeAmount { procedure_id, .. } => Some(procedure_id.as_str()),
            _ => None,
        })
        .collect();
    let corrected = auto_corrections
        .iter()
        .find_map(|correction| match correction {
            AutoCorrection::AmountMismatch { procedure_id, .. }
                if disputed.contains(procedure_id.as_str()) =>
            {
                Some(procedure_id)
            }
            _ => None,
        });
    if let Some(procedure_id) = corrected {
        tracing::warn!(target: BACKEND, "Validation refused: a disputed amount is also corrected");
        return Err(FundPaymentReconciliationTask::DisputedAmountCorrected {
            procedure_id: procedure_id.clone(),
        }
        .into());
    }
    Ok(())
}

/// Orchestrator for creating fund payment groups from reconciliation candidates
///
/// Coordinates between contexts to:
/// 1. Resolve fund labels (e.g., "CPAM n° 931") to fund IDs
/// 2. Create FundPaymentGroups
/// 3. Update procedures with reconciliation status
///
/// A validation reads, plans every write, then writes them on one unit of work
/// (FPA-076, ADR-003).
pub struct FundPaymentReconciliationOrchestrator {
    fund_service: Arc<FundService>,
    pub(super) procedure_service: Arc<ProcedureService>,
    pub(super) fund_payment_service: Arc<FundPaymentService>,
    validation: Arc<dyn StatementValidationTransactionManager>,
}

impl FundPaymentReconciliationOrchestrator {
    pub fn new(
        fund_service: Arc<FundService>,
        procedure_service: Arc<ProcedureService>,
        fund_payment_service: Arc<FundPaymentService>,
        validation: Arc<dyn StatementValidationTransactionManager>,
    ) -> Self {
        Self {
            fund_service,
            procedure_service,
            fund_payment_service,
            validation,
        }
    }

    /// Build the group of every candidate, and add the reconciliation of their
    /// procedures to the plan. Nothing is written.
    ///
    /// A procedure a dispute left `PartiallyReconciled` keeps its status and its
    /// paid amount.
    async fn plan_groups(
        &self,
        plan: &mut ValidationPlan,
        candidates: &[FundPaymentGroupCandidate],
    ) -> Result<Vec<FundPaymentGroup>, FundPaymentReconciliationError> {
        let mut groups = Vec::with_capacity(candidates.len());
        for candidate in candidates {
            let fund_id = plan.fund_id_of(&candidate.fund_label)?;
            groups.push(FundPaymentGroup::new(
                fund_id,
                candidate.payment_date,
                candidate.total_amount,
                candidate.procedure_ids().cloned().collect(),
            )?);
        }

        // FPA-300 — each procedure is reconciled on its group's payment date.
        let date_of: HashMap<String, NaiveDate> = groups
            .iter()
            .flat_map(|g| {
                g.lines
                    .iter()
                    .map(move |l| (l.procedure_id.clone(), g.payment_date))
            })
            .collect();

        let to_read = plan.procedures_to_read(date_of.keys());
        if !to_read.is_empty() {
            let read = self
                .procedure_service
                .read_procedures_by_ids(to_read.clone())
                .await?;
            plan.hold_read(to_read, read)?;
        }

        for procedure in plan
            .new_procedures
            .iter_mut()
            .chain(plan.procedures_to_update.values_mut())
        {
            let Some(payment_date) = date_of.get(&procedure.id) else {
                continue; // corrected, in no group
            };
            *procedure = procedure.clone().reconcile_with_fund_payment(*payment_date);
        }

        Ok(groups)
    }

    /// Write a plan and its groups on one unit of work: all of it, or none
    /// (FPA-076). Listeners are told once it is committed.
    async fn write(
        &self,
        plan: ValidationPlan,
        groups: &[FundPaymentGroup],
        patient_service: &PatientService,
    ) -> Result<(), FundPaymentReconciliationError> {
        let ValidationPlan {
            new_funds,
            new_patients,
            patients_to_update,
            new_procedures,
            procedures_to_update,
            refunds,
            ..
        } = plan;
        let procedures_to_update: Vec<Procedure> = procedures_to_update.into_values().collect();
        let funds_created = !new_funds.is_empty();
        let patients_changed = !(new_patients.is_empty() && patients_to_update.is_empty());
        let groups_to_write = groups.to_vec();

        self.validation
            .run(Box::new(move |uow| {
                Box::pin(async move {
                    uow.create_funds(&new_funds).await?;
                    uow.create_patients(&new_patients).await?;
                    uow.create_procedures(&new_procedures).await?;
                    uow.update_procedures(&procedures_to_update).await?;
                    uow.update_patients(&patients_to_update).await?;
                    uow.create_groups(&groups_to_write).await?;
                    uow.create_refunds(&refunds).await
                })
            }))
            .await
            // The operation makes database writes only — every refusal of the
            // domain was met while planning — so its failure is a database error.
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "statement validation: unit of work failed, nothing was written");
                FundPaymentReconciliationTask::DatabaseError
            })?;

        tracing::info!(
            target: BACKEND,
            count = groups.len(),
            procedure_count = groups.iter().map(|g| g.lines.len()).sum::<usize>(),
            "Fund payment groups created and their procedures reconciled (one unit of work)"
        );

        if funds_created {
            self.fund_service.notify_funds_updated();
        }
        if patients_changed {
            patient_service.notify_patients_updated();
        }
        self.procedure_service.notify_procedures_updated();
        self.fund_payment_service.notify_group_updated();
        Ok(())
    }

    /// Create multiple fund payment groups with auto-corrections (batch operation)
    ///
    /// 1. Refuses a payment already imported, the whole batch with it (FPA-052)
    /// 2. Plans the auto-corrections (corrected, created and linked
    ///    procedures, created and corrected patients, created funds)
    /// 3. Adds the created and linked procedures to their candidates
    /// 4. Plans the groups and the reconciliation of their procedures
    /// 5. Refuses a line its procedures do not settle (FPA-301, FPA-302)
    /// 6. Moves the latest procedure of the patients of the created ones and of the
    ///    corrected ones (PRO-262, PRO-265)
    /// 7. Writes the plan on one unit of work — all of it, or none
    ///    (FPA-076) — then tells listeners
    pub async fn create_multiple_with_auto_corrections(
        &self,
        candidates: Vec<FundPaymentGroupCandidate>,
        auto_corrections: Vec<super::dto::AutoCorrection>,
        patient_service: Arc<PatientService>,
    ) -> Result<Vec<FundPaymentGroup>, FundPaymentReconciliationError> {
        ensure_totals_are_positive(&candidates)?;
        ensure_no_disputed_amount_corrected(&auto_corrections)?;

        let recorded_funds = self.fund_service.read_all_funds().await?;
        self.ensure_none_already_imported(&recorded_funds, &candidates)
            .await?;

        let mut plan = ValidationPlan::of(recorded_funds, &candidates);
        let created_procs = self
            .plan_auto_corrections(&mut plan, &auto_corrections, &patient_service)
            .await?;

        let mut candidates = candidates;
        for placed in created_procs {
            if let Some(line) = candidates
                .iter_mut()
                .flat_map(|candidate| &mut candidate.lines)
                .find(|line| line.line_index == placed.line_index)
            {
                line.procedure_ids.push(placed.procedure_id);
            } else {
                tracing::warn!(
                    target: BACKEND,
                    line_index = placed.line_index,
                    "Created procedure has no matching candidate group"
                );
            }
        }

        // Disputed procedures (PartiallyReconciled) already carry their status
        // and paid amount from the dispute: they keep them.
        let groups = self.plan_groups(&mut plan, &candidates).await?;
        if groups.is_empty() {
            return Err(FundPaymentReconciliationTask::NoValidCandidatesAfterCorrections.into());
        }
        plan.ensure_lines_settled(&candidates)?;
        plan.settle_refund_links(&groups)?;
        plan.track_latest_procedures(&candidates, &patient_service, &self.procedure_service)
            .await?;

        self.write(plan, &groups, &patient_service).await?;

        self.verify_created_groups(&groups).await;

        Ok(groups)
    }

    /// Verify integrity of created fund payment groups (non-blocking)
    ///
    /// This is the SINGLE POINT OF TRUTH for post-persistence integrity verification.
    /// Called once at the very end of the reconciliation process.
    ///
    /// Verifies for each group:
    /// - Sum of procedure amounts matches group.total_amount
    /// - All procedures exist in database
    ///
    /// Logs warnings on failure but never returns an error (data already persisted).
    pub async fn verify_created_groups(&self, groups: &[FundPaymentGroup]) {
        for group in groups {
            if let Err(e) = self.verify_group_integrity(group).await {
                tracing::warn!(
                    target: BACKEND,
                    group_id = %group.id,
                    error = %e,
                    "Post-persistence integrity check failed for fund payment group (data persisted, manual review needed)"
                );
            }
        }

        tracing::info!(
            target: BACKEND,
            count = groups.len(),
            "Post-persistence integrity verification complete"
        );
    }

    /// Verify data integrity AFTER persistence
    ///
    /// This check runs AFTER creating the fund-payment group to ensure the sum of
    /// paid_amount across all procedures equals the group's total_amount.
    /// Uses paid_amount (not billed_amount) because disputed procedures
    /// keep their original billed_amount while paid_amount reflects what
    /// the fund actually paid.
    /// If verification fails, the issue is reported for manual review, but the persisted
    /// data is NOT rolled back.
    async fn verify_group_integrity(&self, group: &FundPaymentGroup) -> anyhow::Result<()> {
        let mut payments_total: i64 = 0;

        // Fetch all persisted procedures in the group and sum their paid_amount
        for line in &group.lines {
            if let Some(procedure) = self
                .procedure_service
                .read_procedure(&line.procedure_id)
                .await?
            {
                payments_total += procedure.amount_paid();
            } else {
                tracing::warn!(
                    target: BACKEND,
                    procedure_id = %line.procedure_id,
                    "Procedure not found during post-persistence integrity check"
                );
                anyhow::bail!(
                    "Procedure {} not found in database after persistence",
                    line.procedure_id
                );
            }
        }

        // Verify the sum of paid_amount matches the group total. No amount is
        // written: the log and its copies in the reports hold none.
        if payments_total != group.total_amount {
            tracing::warn!(
                target: BACKEND,
                group_id = %group.id,
                procedure_count = group.lines.len(),
                "Post-persistence integrity check: sum of paid_amount does not match group total"
            );
            anyhow::bail!(
                "Integrity mismatch in group {}: the sum of paid_amount does not match the group total",
                group.id
            );
        }

        tracing::info!(
            target: BACKEND,
            group_id = %group.id,
            procedure_count = group.lines.len(),
            "Post-persistence integrity check passed: sum of paid_amount matches group total"
        );

        Ok(())
    }

    /// Plan the auto-corrections of the anomalies: nothing is written here.
    ///
    /// 1. Update corrections (amount, fund, date, dispute)
    /// 2. Link corrections (existing procedures, their patient's SSN)
    /// 3. Refund links (negative lines), settled before a patient is created (FPA-242)
    /// 4. Creation corrections (new procedures, and their patient when unknown)
    ///
    /// Returns each created or linked procedure with its line.
    async fn plan_auto_corrections(
        &self,
        plan: &mut ValidationPlan,
        auto_corrections: &[AutoCorrection],
        patient_service: &PatientService,
    ) -> Result<Vec<PlacedProcedure>, FundPaymentReconciliationError> {
        let ssns = ValidationPlan::line_ssns(auto_corrections);
        plan.read_holders(ssns, patient_service).await?;
        let update_stats = self.plan_update_corrections(plan, auto_corrections).await?;
        let linked_procedures = self
            .plan_link_corrections(plan, auto_corrections, patient_service)
            .await?;
        let linked_lines = self
            .plan_refund_links(plan, auto_corrections, patient_service)
            .await?;
        let created_procedures = self
            .plan_create_corrections(plan, auto_corrections, patient_service)
            .await?;

        tracing::info!(
            target: BACKEND,
            total_corrections = auto_corrections.len(),
            amount_corrections = update_stats.amount_corrections,
            fund_corrections = update_stats.fund_corrections,
            date_corrections = update_stats.date_corrections,
            dispute_corrections = update_stats.dispute_corrections,
            corrected_procedures = update_stats.procedure_count,
            created_procedures = created_procedures.len(),
            linked_procedures = linked_procedures.len(),
            linked_lines = linked_lines.len(),
            "Auto-corrections planned"
        );

        let mut all_results = created_procedures;
        all_results.extend(linked_procedures);
        all_results.extend(linked_lines);
        Ok(all_results)
    }

    /// Plan the update corrections (amount, fund, date, dispute): the
    /// procedures are read once and corrected in the plan.
    async fn plan_update_corrections(
        &self,
        plan: &mut ValidationPlan,
        auto_corrections: &[AutoCorrection],
    ) -> Result<CorrectionStats, FundPaymentReconciliationError> {
        use std::collections::HashSet;

        let procedure_ids: HashSet<String> = auto_corrections
            .iter()
            .filter_map(|correction| match correction {
                AutoCorrection::AmountMismatch { procedure_id, .. }
                | AutoCorrection::FundMismatch { procedure_id, .. }
                | AutoCorrection::DateMismatch { procedure_id, .. }
                | AutoCorrection::DisputeAmount { procedure_id, .. } => Some(procedure_id.clone()),
                _ => None,
            })
            .collect();
        if procedure_ids.is_empty() {
            return Ok(CorrectionStats::default());
        }

        let mut procedures: HashMap<String, Procedure> = self
            .procedure_service
            .read_procedures_by_ids(procedure_ids.into_iter().collect())
            .await?
            .into_iter()
            .map(|proc| (proc.id.clone(), proc))
            .collect();

        let mut stats = CorrectionStats::default();
        for correction in auto_corrections {
            match correction {
                AutoCorrection::AmountMismatch {
                    procedure_id,
                    pdf_amount,
                } => {
                    if let Some(procedure) = procedures.get_mut(procedure_id) {
                        procedure.billed_amount = *pdf_amount;
                        plan.corrected_procedures.insert(procedure_id.clone());
                        stats.amount_corrections += 1;
                    }
                }

                AutoCorrection::FundMismatch {
                    procedure_id,
                    pdf_fund_label,
                } => {
                    let fund_id = plan.fund_id_of(pdf_fund_label)?;
                    if let Some(procedure) = procedures.get_mut(procedure_id) {
                        procedure.fund_id = Some(fund_id);
                        plan.corrected_procedures.insert(procedure_id.clone());
                        stats.fund_corrections += 1;
                    }
                }

                AutoCorrection::DateMismatch {
                    procedure_id,
                    pdf_date,
                } => {
                    if let Some(procedure) = procedures.get_mut(procedure_id) {
                        procedure.procedure_date = *pdf_date;
                        plan.corrected_procedures.insert(procedure_id.clone());
                        stats.date_corrections += 1;
                    }
                }

                AutoCorrection::DisputeAmount {
                    procedure_id,
                    paid_amount,
                } => {
                    if let Some(procedure) = procedures.get_mut(procedure_id) {
                        // FPA-212: the rule and its bound are the procedure's.
                        if !procedure.accepts_dispute(*paid_amount) {
                            tracing::warn!(
                                target: BACKEND,
                                "Validation refused: a disputed amount is out of range"
                            );
                            return Err(FundPaymentReconciliationTask::DisputedAmountOutOfRange {
                                procedure_id: procedure_id.clone(),
                            }
                            .into());
                        }
                        procedure.paid_amount = Some(*paid_amount);
                        procedure.payment_status = ProcedureStatus::PartiallyReconciled;
                        stats.dispute_corrections += 1;
                    }
                }

                _ => {} // Skip other correction types
            }
        }

        stats.procedure_count = procedures.len();
        plan.procedures_to_update.extend(procedures);
        Ok(stats)
    }
}

#[cfg(test)]
#[path = "orchestrator_tests.rs"]
mod tests;
