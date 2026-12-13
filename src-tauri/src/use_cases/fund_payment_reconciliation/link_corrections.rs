//! What a validation does of the links the user chose: an existing procedure to a
//! line of the statement (FPA-240), a negative line to the procedure it takes back
//! (FPA-241 to FPA-243).

use std::collections::HashSet;

use chrono::NaiveDate;

use super::dto::{AutoCorrection, NormalizedPdfLine};
use super::error::{FundPaymentReconciliationError, FundPaymentReconciliationTask};
use super::orchestrator::{FundPaymentReconciliationOrchestrator, PlannedSource, ValidationPlan};
use crate::context::fund::FundPaymentGroup;
use crate::context::patient::PatientService;
use crate::context::procedure::{Procedure, ProcedureRefund};
use crate::shared::logger::BACKEND;

/// A negative line linked to its source, until its group is known.
pub(super) struct PlannedRefundLink {
    /// As it was before the link.
    source: Procedure,
    line_procedure_id: String,
}

impl FundPaymentReconciliationOrchestrator {
    /// Plan the link corrections: the patient of a linked procedure takes the
    /// SSN of the PDF (the PDF is always right).
    ///
    /// Returns (fund_label, payment_date, procedure_id) for each linked procedure.
    pub(super) async fn plan_link_corrections(
        &self,
        plan: &mut ValidationPlan,
        auto_corrections: &[AutoCorrection],
        patient_service: &PatientService,
    ) -> Result<Vec<(String, NaiveDate, String)>, FundPaymentReconciliationError> {
        let mut result = Vec::new();

        for correction in auto_corrections {
            if let AutoCorrection::LinkProcedure {
                procedure_id,
                pdf_ssn,
                pdf_fund_label,
                payment_date,
            } = correction
            {
                let procedures = self
                    .procedure_service
                    .read_procedures_by_ids(vec![procedure_id.clone()])
                    .await?;

                if let Some(procedure) = procedures.into_iter().next() {
                    if let Some(mut patient) =
                        patient_service.read_patient(&procedure.patient_id).await?
                    {
                        patient.correct_ssn(pdf_ssn.clone());
                        plan.patient_of_ssn
                            .entry(pdf_ssn.clone())
                            .or_insert_with(|| patient.id.clone());
                        plan.patients_to_update.push(patient);
                    }
                }

                result.push((pdf_fund_label.clone(), *payment_date, procedure_id.clone()));
            }
        }

        Ok(result)
    }

    /// Plan the linked negative lines, in the statement's order: the procedure of
    /// each, for its patient (FPA-242), and its source, both checked (FPA-243).
    /// They become a refund once their group is planned (`settle_refund_links`).
    ///
    /// Returns (fund_label, payment_date, procedure_id) for each line's procedure.
    pub(super) async fn plan_refund_links(
        &self,
        plan: &mut ValidationPlan,
        auto_corrections: &[AutoCorrection],
        patient_service: &PatientService,
    ) -> Result<Vec<(String, NaiveDate, String)>, FundPaymentReconciliationError> {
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
        links.sort_by_key(|(line, _)| line.line_index);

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
            let source = self.read_refund_source(plan, source_id).await?;
            self.name_patient_of_line(plan, &line.ssn, &source.patient_id, patient_service)
                .await?;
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
            result.push((
                line.fund_name.clone(),
                line.payment_date,
                line_procedure_id.clone(),
            ));
            plan.refund_links.push(PlannedRefundLink {
                source,
                line_procedure_id,
            });
        }
        Ok(result)
    }

    /// REF-254 — the source as this validation leaves it, refused when it cannot be
    /// refunded.
    async fn read_refund_source(
        &self,
        plan: &ValidationPlan,
        source_id: &str,
    ) -> Result<Procedure, FundPaymentReconciliationError> {
        let source = match plan.procedures_to_update.get(source_id) {
            Some(planned) => Some(planned.clone()),
            None => self
                .procedure_service
                .read_procedures_by_ids(vec![source_id.to_string()])
                .await?
                .into_iter()
                .next(),
        };
        source.filter(Procedure::is_refundable).ok_or_else(|| {
            refused(FundPaymentReconciliationTask::RefundSourceNotEligible {
                procedure_id: source_id.to_string(),
            })
        })
    }

    /// FPA-242 — when nobody holds a linked line's SSN, its patient is the source's,
    /// who takes the SSN only if they have none. The first line of an SSN decides.
    async fn name_patient_of_line(
        &self,
        plan: &mut ValidationPlan,
        ssn: &str,
        source_patient_id: &str,
        patient_service: &PatientService,
    ) -> Result<(), FundPaymentReconciliationError> {
        if plan.patient_of_ssn.contains_key(ssn)
            || patient_service.find_patient_by_ssn(ssn).await?.is_some()
        {
            return Ok(());
        }
        let planned = plan
            .patients_to_update
            .iter_mut()
            .find(|patient| patient.id == source_patient_id);
        if let Some(patient) = planned {
            // A record that has an SSN keeps it; the line's SSN is still theirs below.
            let _ = patient.take_missing_ssn(ssn);
        } else if let Some(mut patient) = patient_service.read_patient(source_patient_id).await? {
            if patient.take_missing_ssn(ssn) {
                plan.patients_to_update.push(patient);
            }
        }
        plan.patient_of_ssn
            .insert(ssn.to_string(), source_patient_id.to_string());
        Ok(())
    }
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

/// FPA-243 — the whole validation is refused, before its first write.
fn refused(reason: FundPaymentReconciliationTask) -> FundPaymentReconciliationError {
    tracing::warn!(target: BACKEND, %reason, "Validation refused: a negative line cannot be linked");
    reason.into()
}
