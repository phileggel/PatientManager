//! What a validation does of the links the user chose: an existing procedure to a
//! line of the statement (FPA-240, FPA-240A, FPA-240B, FPA-245, FPA-246), a negative line to the procedure it
//! takes back (FPA-241 to FPA-243).

use std::collections::{HashMap, HashSet};

use super::create_corrections::PlannedSource;
use super::dto::{AnomalyType, AutoCorrection, NormalizedPdfLine};
use super::error::{FundPaymentReconciliationError, FundPaymentReconciliationTask};
use super::orchestrator::FundPaymentReconciliationOrchestrator;
use super::validation_plan::{PlacedProcedure, ValidationPlan};
use crate::context::fund::FundPaymentGroup;
use crate::context::patient::{Patient, PatientService};
use crate::context::procedure::{Procedure, ProcedureRefund};
use crate::shared::logger::BACKEND;

/// A negative line linked to its source, until its group is known.
pub(super) struct PlannedRefundLink {
    /// As it was before the link.
    source: Procedure,
    line_procedure_id: String,
}

/// An existing procedure linked to a line of the statement (FPA-240).
struct ProcedureLink<'a> {
    line_index: u32,
    procedure_id: &'a str,
    ssn: &'a str,
    fund_label: &'a str,
    amount: i64,
}

impl<'a> ProcedureLink<'a> {
    fn of(correction: &'a AutoCorrection) -> Option<Self> {
        match correction {
            AutoCorrection::LinkProcedure {
                line_index,
                procedure_id,
                pdf_ssn,
                pdf_fund_label,
                pdf_amount,
                ..
            } => Some(Self {
                line_index: *line_index,
                procedure_id,
                ssn: pdf_ssn,
                fund_label: pdf_fund_label,
                amount: *pdf_amount,
            }),
            _ => None,
        }
    }
}

impl FundPaymentReconciliationOrchestrator {
    /// Plan the link corrections, in the statement's order (FPA-246): the patient of a
    /// linked procedure takes the first SSN of its lines that they may (FPA-245), the
    /// statement being right. The holders of these SSNs are read before. Each becomes a
    /// fund's to pay (FPA-240C). A procedure on two lines is refused (FPA-248), as is one
    /// that still differs from its line once the other corrections are planned (FPA-240B).
    ///
    /// Returns each linked procedure with its line.
    pub(super) async fn plan_link_corrections(
        &self,
        plan: &mut ValidationPlan,
        auto_corrections: &[AutoCorrection],
        patient_service: &PatientService,
    ) -> Result<Vec<PlacedProcedure>, FundPaymentReconciliationError> {
        let mut links: Vec<ProcedureLink> = auto_corrections
            .iter()
            .filter_map(ProcedureLink::of)
            .collect();
        if links.is_empty() {
            return Ok(Vec::new());
        }
        links.sort_by_key(|link| link.line_index);
        ensure_linked_once(plan, &links)?;

        let procedure_ids = links.iter().map(|l| l.procedure_id.to_string()).collect();
        let read = self
            .procedure_service
            .read_procedures_by_ids(procedure_ids)
            .await?;
        ensure_settled(plan, &links, &read, auto_corrections)?;
        let patient_of: HashMap<String, String> = read
            .iter()
            .map(|procedure| (procedure.id.clone(), procedure.patient_id.clone()))
            .collect();
        plan.expect_from_fund(read);
        let patient_ids: Vec<String> = patient_of.values().cloned().collect();
        // The patients still to take an SSN: one who took theirs leaves.
        let mut patients: HashMap<String, Patient> = patient_service
            .read_patients_by_ids(&patient_ids)
            .await?
            .into_iter()
            .map(|patient| (patient.id.clone(), patient))
            .collect();

        for link in &links {
            let Some(patient_id) = patient_of.get(link.procedure_id) else {
                continue;
            };
            if !plan.may_link_give(link.ssn, patient_id) {
                continue;
            }
            if let Some(mut patient) = patients.remove(patient_id) {
                patient.correct_ssn(link.ssn.to_string());
                plan.patient_of_ssn
                    .insert(link.ssn.to_string(), patient.id.clone());
                plan.patients_to_update.push(patient);
            }
        }

        Ok(links
            .into_iter()
            .map(|link| PlacedProcedure {
                line_index: link.line_index,
                procedure_id: link.procedure_id.to_string(),
            })
            .collect())
    }

    /// Plan the linked negative lines, in the statement's order: the procedure of
    /// each, for its patient (FPA-242), and its source, both checked (FPA-243).
    /// They become a refund once their group is planned (`settle_refund_links`).
    ///
    /// Returns the procedure of each line, with the line.
    pub(super) async fn plan_refund_links(
        &self,
        plan: &mut ValidationPlan,
        auto_corrections: &[AutoCorrection],
        patient_service: &PatientService,
    ) -> Result<Vec<PlacedProcedure>, FundPaymentReconciliationError> {
        let mut links: Vec<(&NormalizedPdfLine, &str)> = auto_corrections
            .iter()
            .filter_map(|correction| match correction {
                AutoCorrection::LinkRefund {
                    line,
                    source_procedure_id,
                } => Some((line, source_procedure_id.as_str())),
                _ => None,
            })
            .collect();
        if links.is_empty() {
            return Ok(Vec::new());
        }
        links.sort_by_key(|(line, _)| line.line_index);

        let sources = self.read_refund_sources(plan, &links).await?;
        let source_patients: Vec<String> = sources.values().map(|s| s.patient_id.clone()).collect();
        let patients: HashMap<String, Patient> = patient_service
            .read_patients_by_ids(&source_patients)
            .await?
            .into_iter()
            .map(|patient| (patient.id.clone(), patient))
            .collect();

        let line_ssns = links.iter().map(|(line, _)| line.ssn.as_str()).collect();
        plan.read_holders(line_ssns, patient_service).await?;

        let mut chosen = HashSet::new();
        let mut result = Vec::new();
        for (line, source_id) in links {
            if line.amount >= 0 {
                return Err(refused(
                    FundPaymentReconciliationTask::LinkedLineNotNegative,
                ));
            }
            if !chosen.insert(source_id) {
                return Err(refused(
                    FundPaymentReconciliationTask::RefundSourceLinkedTwice {
                        procedure_id: source_id.to_string(),
                    },
                ));
            }
            let source = sources
                .get(source_id)
                .filter(|source| source.is_refundable())
                .cloned()
                .ok_or_else(|| {
                    refused(FundPaymentReconciliationTask::RefundSourceNotEligible {
                        procedure_id: source_id.to_string(),
                    })
                })?;
            name_patient_of_line(plan, &line.ssn, &source.patient_id, &patients);
            let line_procedure_id = self
                .plan_procedure(
                    plan,
                    &PlannedSource {
                        ssn: &line.ssn,
                        patient_name: &line.patient_name,
                        fund_label: &line.fund_name,
                    },
                    line.procedure_start_date,
                    line.amount,
                    patient_service,
                )
                .await?;
            result.push(PlacedProcedure {
                line_index: line.line_index,
                procedure_id: line_procedure_id.clone(),
            });
            plan.refund_links.push(PlannedRefundLink {
                source,
                line_procedure_id,
            });
        }
        Ok(result)
    }

    /// REF-254 — the sources as this validation leaves them, by id; one nobody knows
    /// is left out.
    async fn read_refund_sources(
        &self,
        plan: &ValidationPlan,
        links: &[(&NormalizedPdfLine, &str)],
    ) -> Result<HashMap<String, Procedure>, FundPaymentReconciliationError> {
        let (planned, to_read): (Vec<&str>, Vec<&str>) = links
            .iter()
            .map(|(_, source_id)| *source_id)
            .partition(|id| plan.procedures_to_update.contains_key(*id));
        let to_read = to_read.into_iter().map(str::to_string).collect();
        let read = self
            .procedure_service
            .read_procedures_by_ids(to_read)
            .await?;
        Ok(planned
            .into_iter()
            .filter_map(|id| plan.procedures_to_update.get(id).cloned())
            .chain(read)
            .map(|source| (source.id.clone(), source))
            .collect())
    }
}

/// FPA-242 — when nobody holds a linked line's SSN, its patient is the source's,
/// who takes the SSN only if they have none. The first line of an SSN decides.
fn name_patient_of_line(
    plan: &mut ValidationPlan,
    ssn: &str,
    source_patient_id: &str,
    patients: &HashMap<String, Patient>,
) {
    let held = (plan.holders_of_ssn.get(ssn)).is_some_and(|holders| !holders.is_empty());
    if plan.patient_of_ssn.contains_key(ssn) || held {
        return;
    }
    let planned = plan
        .patients_to_update
        .iter_mut()
        .find(|patient| patient.id == source_patient_id);
    if let Some(patient) = planned {
        // A record that has an SSN keeps it; the line's SSN is still theirs below.
        let _ = patient.take_missing_ssn(ssn);
    } else if let Some(mut patient) = patients.get(source_patient_id).cloned() {
        if patient.take_missing_ssn(ssn) {
            plan.patients_to_update.push(patient);
        }
    }
    plan.patient_of_ssn
        .insert(ssn.to_string(), source_patient_id.to_string());
}

impl ValidationPlan {
    /// REF-253 — once the groups are planned, each linked line becomes the refund of
    /// its source, which becomes overpaid.
    pub(super) fn settle_refund_links(
        &mut self,
        groups: &[FundPaymentGroup],
    ) -> Result<(), FundPaymentReconciliationError> {
        for link in std::mem::take(&mut self.refund_links) {
            let PlannedRefundLink {
                source,
                line_procedure_id,
            } = link;
            let group = groups.iter().find(|group| {
                group
                    .lines
                    .iter()
                    .any(|line| line.procedure_id == line_procedure_id)
            });
            let line = self
                .new_procedures
                .iter_mut()
                .find(|procedure| procedure.id == line_procedure_id);
            // Its payment is not of this validation: set aside as already imported (FPA-051).
            let (Some(group), Some(line)) = (group, line) else {
                return Err(refused(
                    FundPaymentReconciliationTask::PaymentAlreadyImported,
                ));
            };
            *line = line.clone().become_refund_of(&source);
            self.refunds.push(ProcedureRefund::linked(
                &source,
                line,
                group.id.clone(),
                group.payment_date,
            ));
            self.procedures_to_update
                .insert(source.id.clone(), source.become_overpaid());
        }
        Ok(())
    }
}

/// FPA-248 — a linked procedure is on no other line, linked or matched.
fn ensure_linked_once(
    plan: &ValidationPlan,
    links: &[ProcedureLink],
) -> Result<(), FundPaymentReconciliationError> {
    let mut linked = HashSet::new();
    for link in links {
        let procedure_id = link.procedure_id;
        if plan.matched_procedures.contains(procedure_id) || !linked.insert(procedure_id) {
            return Err(refused(
                FundPaymentReconciliationTask::ProcedureLinkedTwice {
                    procedure_id: procedure_id.to_string(),
                },
            ));
        }
    }
    Ok(())
}

/// FPA-240A — what a procedure linked by hand differs by from its line, the amount first.
/// The one statement of the rule.
pub(super) fn linked_differences(
    billed_amount: i64,
    fund_id: Option<&str>,
    line_amount: i64,
    line_funds: &[String],
) -> Vec<AnomalyType> {
    let mut differences = Vec::new();
    if billed_amount != line_amount {
        differences.push(AnomalyType::AmountMismatch);
    }
    if !fund_id.is_some_and(|fund_id| line_funds.iter().any(|id| id == fund_id)) {
        differences.push(AnomalyType::FundMismatch);
    }
    differences
}

/// FPA-240B — no linked procedure, as the corrections leave it, differs from its line, but
/// for an amount disputed at the line's.
fn ensure_settled(
    plan: &ValidationPlan,
    links: &[ProcedureLink],
    read: &[Procedure],
    auto_corrections: &[AutoCorrection],
) -> Result<(), FundPaymentReconciliationError> {
    for link in links {
        let stored = || read.iter().find(|p| p.id == link.procedure_id);
        let corrected = plan.procedures_to_update.get(link.procedure_id);
        // One that is gone is refused with its own error (FPA-249).
        let Some(procedure) = corrected.or_else(stored) else {
            continue;
        };
        let is_disputed = auto_corrections.iter().any(|correction| {
            matches!(correction, AutoCorrection::DisputeAmount { procedure_id, paid_amount }
                if procedure_id == link.procedure_id && *paid_amount == link.amount)
        });
        let differs = linked_differences(
            procedure.billed_amount,
            procedure.fund_id.as_deref(),
            link.amount,
            &plan.fund_ids_named(link.fund_label),
        )
        .into_iter()
        .any(|difference| !(is_disputed && difference == AnomalyType::AmountMismatch));
        if differs {
            return Err(refused(
                FundPaymentReconciliationTask::LinkedProcedureDiffers {
                    procedure_id: link.procedure_id.to_string(),
                },
            ));
        }
    }
    Ok(())
}

/// FPA-240B, FPA-243, FPA-248 — the whole validation is refused, before its first write.
fn refused(reason: FundPaymentReconciliationTask) -> FundPaymentReconciliationError {
    tracing::warn!(target: BACKEND, %reason, "Validation refused: a link cannot be made");
    reason.into()
}

#[cfg(test)]
#[path = "link_corrections_tests.rs"]
mod tests;
