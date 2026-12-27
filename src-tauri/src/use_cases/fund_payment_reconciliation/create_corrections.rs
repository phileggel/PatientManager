//! What a validation creates for the lines the user chose to create: a procedure, or one per
//! part of a split line (FPA-250, FPA-257), with its patient and its fund.

use chrono::NaiveDate;

use super::dto::AutoCorrection;
use super::error::FundPaymentReconciliationError;
use super::orchestrator::FundPaymentReconciliationOrchestrator;
use super::split::read_split;
use super::validation_plan::{PlacedProcedure, ValidationPlan};
use crate::context::patient::{Patient, PatientService};
use crate::context::procedure::{PaymentMethod, Procedure, ProcedureStatus, ProcedureType};
use crate::shared::logger::BACKEND;

/// What a planned procedure takes from its PDF line (FPA-250, FPA-257).
pub(super) struct PlannedSource<'a> {
    pub(super) ssn: &'a str,
    pub(super) patient_name: &'a str,
    pub(super) fund_label: &'a str,
}

impl FundPaymentReconciliationOrchestrator {
    /// Plan the creation corrections: a procedure for each created one and for
    /// each part of a split line (FPA-250, FPA-257), with its patient (found
    /// by SSN, already planned, or new) and its fund. A split is read again
    /// here: the backend judges it at validation too (FPA-258).
    ///
    /// Returns each planned procedure with its line.
    pub(super) async fn plan_create_corrections(
        &self,
        plan: &mut ValidationPlan,
        auto_corrections: &[AutoCorrection],
        patient_service: &PatientService,
    ) -> Result<Vec<PlacedProcedure>, FundPaymentReconciliationError> {
        let mut result = Vec::new();

        for correction in auto_corrections {
            match correction {
                AutoCorrection::CreateProcedure {
                    line_index,
                    ssn,
                    patient_name,
                    procedure_date,
                    billed_amount,
                    pdf_fund_label,
                } => {
                    let source = PlannedSource {
                        ssn,
                        patient_name,
                        fund_label: pdf_fund_label,
                    };
                    let id = self
                        .plan_procedure(
                            plan,
                            &source,
                            *procedure_date,
                            *billed_amount,
                            patient_service,
                        )
                        .await?;
                    result.push(PlacedProcedure {
                        line_index: *line_index,
                        procedure_id: id,
                    });
                }
                AutoCorrection::SplitIntoProcedures { line, parts } => {
                    let read = read_split(line, parts)?;
                    let source = PlannedSource {
                        ssn: &line.ssn,
                        patient_name: &line.patient_name,
                        fund_label: &line.fund_name,
                    };
                    for (procedure_date, billed_amount) in read {
                        let id = self
                            .plan_procedure(
                                plan,
                                &source,
                                procedure_date,
                                billed_amount,
                                patient_service,
                            )
                            .await?;
                        result.push(PlacedProcedure {
                            line_index: line.line_index,
                            procedure_id: id,
                        });
                    }
                }
                // Corrections of existing procedures create nothing here.
                AutoCorrection::AmountMismatch { .. }
                | AutoCorrection::FundMismatch { .. }
                | AutoCorrection::DateMismatch { .. }
                | AutoCorrection::LinkProcedure { .. }
                | AutoCorrection::LinkRefund { .. }
                | AutoCorrection::DisputeAmount { .. } => {}
            }
        }

        Ok(result)
    }

    /// Plan one "Import" procedure of a PDF line (FPA-250, FPA-259): its patient found
    /// by SSN, already planned, or new; its fund from the line's label.
    pub(super) async fn plan_procedure(
        &self,
        plan: &mut ValidationPlan,
        source: &PlannedSource<'_>,
        procedure_date: NaiveDate,
        billed_amount: i64,
        patient_service: &PatientService,
    ) -> Result<String, FundPaymentReconciliationError> {
        let known = plan.stored_holder(source.ssn, patient_service).await?;
        let patient_id = match (known, plan.patient_of_ssn.get(source.ssn)) {
            (Some(patient_id), _) => patient_id,
            (None, Some(patient_id)) => patient_id.clone(),
            (None, None) => {
                tracing::info!(target: BACKEND, "Patient not found by SSN, creating new patient");
                let patient = Patient::new(
                    false,
                    Some(source.patient_name.to_string()),
                    Some(source.ssn.to_string()),
                )?;
                let patient_id = patient.id.clone();
                plan.new_patients.push(patient);
                plan.patient_of_ssn
                    .insert(source.ssn.to_string(), patient_id.clone());
                patient_id
            }
        };

        let fund_id = plan.fund_id_of(source.fund_label)?;

        let procedure = Procedure::new(
            patient_id,
            Some(fund_id),
            ProcedureType::RESERVED_ID.to_string(),
            procedure_date,
            billed_amount,
            PaymentMethod::None,
            None, // fund_reconciliation_date — set with its group
            None,
            None,
            ProcedureStatus::None,
        )?;
        let id = procedure.id.clone();
        plan.new_procedures.push(procedure);
        Ok(id)
    }
}
