use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use chrono::{Datelike, NaiveDate};

use crate::context::fund::{Fund, FundService};
use crate::context::patient::{Patient, PatientService};
use crate::context::procedure::{
    ProcedureCandidate, ProcedureError, ProcedureService, ProcedureType, ProcedureTypeService,
};
use crate::shared::logger::BACKEND;
use crate::use_cases::excel_import::dto::{ImportExecutionResult, ParseExcelResponse};
use crate::use_cases::excel_import::error::ExcelImportError;
use crate::use_cases::excel_import::excel_codec::{sheet_nominal_month, SkipReason, SkippedRow};
use crate::use_cases::excel_import::uow::ExcelImportTransactionManager;
use crate::use_cases::procedure_orchestration::ProcedureOrchestrationService;

/// The default type a mapping may hold (EXI-130). It has no row of its own.
const DEFAULT_TYPE_ID: &str = "imported-from-excel";

/// The procedure type a mapped id is stored as: the default type becomes the
/// reserved type, every other id is kept (EXI-131).
fn stored_type_id(mapped: &str) -> String {
    if mapped == DEFAULT_TYPE_ID {
        ProcedureType::RESERVED_ID.to_string()
    } else {
        mapped.to_string()
    }
}

/// Orchestrates the full Excel import workflow on the backend.
///
/// Replaces the frontend orchestration logic: resolves temp_ids, finds or creates
/// patients/funds, then batch-creates procedures (which updates patient latest_xx fields).
/// Everything it reads comes first; everything it writes is one unit of work (EXI-175).
pub struct ExcelImportOrchestrator {
    patient_service: Arc<PatientService>,
    fund_service: Arc<FundService>,
    procedure_service: Arc<ProcedureService>,
    procedure_type_service: Arc<ProcedureTypeService>,
    procedure_orchestration: Arc<ProcedureOrchestrationService>,
    transaction_manager: Arc<dyn ExcelImportTransactionManager>,
}

impl ExcelImportOrchestrator {
    pub fn new(
        patient_service: Arc<PatientService>,
        fund_service: Arc<FundService>,
        procedure_service: Arc<ProcedureService>,
        procedure_type_service: Arc<ProcedureTypeService>,
        procedure_orchestration: Arc<ProcedureOrchestrationService>,
        transaction_manager: Arc<dyn ExcelImportTransactionManager>,
    ) -> Self {
        Self {
            patient_service,
            fund_service,
            procedure_service,
            procedure_type_service,
            procedure_orchestration,
            transaction_manager,
        }
    }

    /// Execute the full import: resolve patients, funds, then create procedures.
    ///
    /// `procedure_type_mapping` maps `procedure_type_tmp_id → procedure_type_id`.
    /// `selected_sheets` is the list of canonical sheet names (`"Jan"`, `"Fév"`, …)
    /// the user chose to import (EXI-270 — sheet-based selection).
    /// For each selected sheet: derive its nominal month, check blocking; if blocking
    /// procedures exist for that month the sheet is skipped, otherwise existing
    /// procedures for that month are deleted before re-import, in the same unit of
    /// work as every creation (EXI-175).
    /// The year of each (year, month) DB key is derived once from the first valid
    /// `procedure_date` in the parsed payload. If no valid date exists, block + delete
    /// are skipped entirely.
    #[expect(
        clippy::too_many_lines,
        reason = "one unit of work whose steps share its counters; cut by the tickets that change it"
    )]
    pub async fn execute_import(
        &self,
        parsed_data: ParseExcelResponse,
        procedure_type_mapping: HashMap<String, String>,
        selected_sheets: Vec<String>,
    ) -> Result<ImportExecutionResult, ExcelImportError> {
        tracing::debug!(
            target: BACKEND,
            patients = parsed_data.patients.len(),
            funds = parsed_data.funds.len(),
            procedures = parsed_data.procedures.len(),
            "Starting Excel import execution"
        );

        // ── Step 0: EXI-151 — every mapped type exists, before any write ─────
        let mut mapped_types: Vec<&String> = procedure_type_mapping
            .values()
            .filter(|id| id.as_str() != DEFAULT_TYPE_ID)
            .collect();
        mapped_types.sort();
        mapped_types.dedup();
        for type_id in mapped_types {
            match self
                .procedure_type_service
                .read_procedure_type(type_id)
                .await
            {
                Ok(_) => {}
                Err(ProcedureError::ProcedureTypeNotFound { procedure_type_id }) => {
                    tracing::warn!(target: BACKEND, "Import refused: a mapped procedure type does not exist");
                    return Err(ExcelImportError::ProcedureTypeNotFound { procedure_type_id });
                }
                Err(e) => {
                    tracing::error!(target: BACKEND, err = ?e, "Failed to check a mapped procedure type");
                    return Err(ExcelImportError::ImportFailed);
                }
            }
        }

        // ── Step 1: Patients ─────────────────────────────────────────────────
        let mut patients_map: HashMap<String, String> = HashMap::new();
        let mut patients_reused = 0u32;
        let mut new_patients: Vec<Patient> = Vec::new();

        for excel_patient in &parsed_data.patients {
            // EXI-080: prefer SSN-based lookup when an SSN is present;
            // otherwise fall back to a case-insensitive name lookup so a
            // repeated import does not stack a fresh blank-SSN row.
            let existing = if !excel_patient.ssn.is_empty() {
                self.patient_service
                    .find_patient_by_ssn(&excel_patient.ssn)
                    .await
                    .map_err(|e| {
                        // reviewer-backend FP: err = ?e carries no PII — PatientError
                        // variants hold only IDs, never SSN/name (see PR #59).
                        tracing::error!(target: BACKEND, err = ?e, "Failed to look up patient by SSN");
                        ExcelImportError::ImportFailed
                    })?
            } else if !excel_patient.name.is_empty() {
                self.patient_service
                    .find_patient_by_name(&excel_patient.name)
                    .await
                    .map_err(|e| {
                        tracing::error!(target: BACKEND, err = ?e, "Failed to look up patient by name");
                        ExcelImportError::ImportFailed
                    })?
            } else {
                None
            };

            if let Some(existing) = existing {
                patients_reused += 1;
                patients_map.insert(excel_patient.temp_id.clone(), existing.id);
                continue;
            }

            let patient = Patient::new_with_temp_id(
                false,
                (!excel_patient.name.is_empty()).then(|| excel_patient.name.clone()),
                (!excel_patient.ssn.is_empty()).then(|| excel_patient.ssn.clone()),
                excel_patient.temp_id.clone(),
            )
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "Invalid patient in the workbook");
                ExcelImportError::PatientInvalid
            })?;
            patients_map.insert(excel_patient.temp_id.clone(), patient.id.clone());
            new_patients.push(patient);
        }

        let patients_created = new_patients.len() as u32;

        tracing::info!(
            target: BACKEND,
            created = patients_created,
            reused = patients_reused,
            "Patients resolved"
        );

        // ── Step 2: Funds ─────────────────────────────────────────────────────
        let mut funds_map: HashMap<String, String> = HashMap::new();
        let mut funds_reused = 0u32;
        let mut new_funds: Vec<Fund> = Vec::new();

        for excel_fund in &parsed_data.funds {
            if let Some(existing) = self
                .fund_service
                .find_fund_by_identifier(&excel_fund.fund_identifier)
                .await
                .map_err(|e| {
                    tracing::error!(target: BACKEND, err = ?e, "Failed to look up fund by identifier");
                    ExcelImportError::ImportFailed
                })?
            {
                funds_reused += 1;
                funds_map.insert(excel_fund.temp_id.clone(), existing.id);
            } else {
                let fund = Fund::new_with_temp_id(
                    excel_fund.fund_identifier.clone(),
                    excel_fund.fund_name.clone(),
                    excel_fund.temp_id.clone(),
                )
                .map_err(|e| {
                    tracing::error!(target: BACKEND, err = ?e, "Invalid fund in the workbook");
                    ExcelImportError::FundInvalid
                })?;
                funds_map.insert(excel_fund.temp_id.clone(), fund.id.clone());
                new_funds.push(fund);
            }
        }

        let funds_created = new_funds.len() as u32;

        tracing::info!(
            target: BACKEND,
            created = funds_created,
            reused = funds_reused,
            "Funds resolved"
        );

        // ── Step 3: Sheet validation ─────────────────────────────────────────
        //
        // Block/delete is per-month at the DB level (procedure_service keys on
        // "YYYY-MM"), but selection is per-sheet (EXI-270). Derive the workbook
        // year once from the first valid procedure_date; if none exists, skip
        // block/delete entirely — every row will fail EXI-280 in step 4 and
        // surface in skipped_procedures, so DB state is left untouched.
        let workbook_year: Option<i32> = parsed_data
            .procedures
            .iter()
            .find_map(|p| NaiveDate::parse_from_str(&p.procedure_date, "%Y-%m-%d").ok())
            .map(|d| d.year());

        let mut blocked_months: Vec<String> = Vec::new();
        let mut blocked_sheets: HashMap<String, String> = HashMap::new();
        let mut allowed_sheets: HashSet<String> = HashSet::new();
        let mut months_to_clear: Vec<String> = Vec::new();

        if let Some(year) = workbook_year {
            for sheet in &selected_sheets {
                let Some(month) = sheet_nominal_month(sheet) else {
                    // Unknown sheet name — still mark allowed so rows reach step 4
                    // and EXI-281 surfaces them in the skip report. Block/delete
                    // not possible without a canonical month.
                    tracing::warn!(target: BACKEND, sheet = %sheet, "Unknown sheet name in selection — no block/delete possible");
                    allowed_sheets.insert(sheet.clone());
                    continue;
                };
                let month_key = format!("{:04}-{:02}", year, month);
                if self
                    .procedure_service
                    .has_blocking_procedures_in_month(&month_key)
                    .await
                    .map_err(|e| {
                        tracing::error!(target: BACKEND, err = ?e, month = %month_key, "Failed to check blocking procedures for month");
                        ExcelImportError::ImportFailed
                    })?
                {
                    tracing::warn!(target: BACKEND, month = %month_key, sheet = %sheet, "Month blocked: it holds a fund payment or a procedure with a blocking status");
                    blocked_sheets.insert(sheet.clone(), month_key.clone());
                    blocked_months.push(month_key);
                } else {
                    months_to_clear.push(month_key);
                    allowed_sheets.insert(sheet.clone());
                }
            }
        } else {
            // No valid procedure_date in the workbook — cannot derive year for
            // DB month keys. Skip block/delete entirely but still mark every
            // selected sheet as allowed so each row reaches step 4 and surfaces
            // in skipped_procedures via EXI-280 (every row will fail the date
            // gate by definition).
            allowed_sheets.extend(selected_sheets.iter().cloned());
        }

        // ── Step 4: Procedures ────────────────────────────────────────────────
        //
        // Gate ordering (EXI-180):
        //   (1) sheet filter           — EXI-270 (allowed_sheets membership)
        //   (2) patient resolution     — EXI-080 / EXI-110 implicit
        //   (3) type mapping check     — EXI-150 (R25)
        //   (4) date format gate       — EXI-280 (procedure_date + confirmed_payment_date)
        //   (5) month-match gate       — EXI-281 (procedure_date.month == sheet.month)
        //   (6) ProcedureCandidate built
        //
        // Soft-skip taxonomy: an unselected sheet bumps `procedures_skipped`
        // only; every other gate ALSO appends to `skipped_procedures`
        // (EXI-290) so the user sees what went wrong.
        let mut candidates: Vec<ProcedureCandidate> = Vec::new();
        let mut procedures_skipped = 0u32;
        let mut skipped_procedures: Vec<SkippedRow> = Vec::new();

        for excel_proc in &parsed_data.procedures {
            // (1) EXI-270 — sheet filter.
            // sheet_month equality vs the canonicalized allowed_sheets set
            // (parser writes canonical names; FE selection passes them
            // through verbatim).
            // EXI-290 — a row of a blocked month is reported, one of an
            // unselected sheet only counted.
            if let Some(month) = blocked_sheets.get(&excel_proc.sheet_month) {
                skipped_procedures.push(SkippedRow {
                    sheet: excel_proc.sheet_month.clone(),
                    row_number: excel_proc.source_row,
                    reason: SkipReason::MonthBlocked {
                        month: month.clone(),
                    },
                });
                procedures_skipped += 1;
                continue;
            }
            if !allowed_sheets.contains(&excel_proc.sheet_month) {
                procedures_skipped += 1;
                continue;
            }

            // (2) Patient resolution.
            let Some(patient_id) = patients_map.get(&excel_proc.patient_temp_id).cloned() else {
                tracing::debug!(
                    target: BACKEND,
                    patient_temp_id = %excel_proc.patient_temp_id,
                    "Skipping procedure: patient temp_id not resolved"
                );
                skipped_procedures.push(SkippedRow {
                    sheet: excel_proc.sheet_month.clone(),
                    row_number: excel_proc.source_row,
                    reason: SkipReason::PatientNotResolved,
                });
                procedures_skipped += 1;
                continue;
            };

            // (3) EXI-150 — type mapping check.
            let Some(procedure_type_id) = procedure_type_mapping
                .get(&excel_proc.procedure_type_tmp_id)
                .map(|id| stored_type_id(id))
            else {
                tracing::debug!(
                    target: BACKEND,
                    type_tmp_id = %excel_proc.procedure_type_tmp_id,
                    "Skipping procedure: procedure type not mapped"
                );
                skipped_procedures.push(SkippedRow {
                    sheet: excel_proc.sheet_month.clone(),
                    row_number: excel_proc.source_row,
                    reason: SkipReason::UnmappedAmount {
                        amount: excel_proc.amount,
                    },
                });
                procedures_skipped += 1;
                continue;
            };

            let fund_id = excel_proc
                .fund_temp_id
                .as_ref()
                .and_then(|temp_id| funds_map.get(temp_id).cloned());

            // (4) EXI-280 — procedure_date format gate.
            let procedure_date =
                match NaiveDate::parse_from_str(&excel_proc.procedure_date, "%Y-%m-%d") {
                    Ok(d) => d,
                    Err(_) => {
                        tracing::warn!(
                            target: BACKEND,
                            sheet = %excel_proc.sheet_month,
                            row = excel_proc.source_row,
                            "EXI-280 procedure_date format gate failed"
                        );
                        skipped_procedures.push(SkippedRow {
                            sheet: excel_proc.sheet_month.clone(),
                            row_number: excel_proc.source_row,
                            reason: SkipReason::InvalidProcedureDate {
                                value: excel_proc.procedure_date.clone(),
                            },
                        });
                        procedures_skipped += 1;
                        continue;
                    }
                };

            // (4b) EXI-280 — confirmed_payment_date format gate (when present and non-empty).
            let confirmed_payment_date = match excel_proc
                .confirmed_payment_date
                .as_deref()
                .filter(|s| !s.is_empty())
            {
                None => None,
                Some(raw) => match NaiveDate::parse_from_str(raw, "%Y-%m-%d") {
                    Ok(d) => Some(d),
                    Err(_) => {
                        tracing::warn!(
                            target: BACKEND,
                            sheet = %excel_proc.sheet_month,
                            row = excel_proc.source_row,
                            "EXI-280 confirmed_payment_date format gate failed"
                        );
                        skipped_procedures.push(SkippedRow {
                            sheet: excel_proc.sheet_month.clone(),
                            row_number: excel_proc.source_row,
                            reason: SkipReason::InvalidConfirmedPaymentDate {
                                value: raw.to_string(),
                            },
                        });
                        procedures_skipped += 1;
                        continue;
                    }
                },
            };

            // (5) EXI-281 — procedure_date month must equal sheet's nominal month.
            // Soft-skip on unknown sheet name (defensive — should not occur given
            // upstream canonicalization, but never panic).
            let Some(expected_month) = sheet_nominal_month(&excel_proc.sheet_month) else {
                tracing::warn!(
                    target: BACKEND,
                    sheet = %excel_proc.sheet_month,
                    row = excel_proc.source_row,
                    "EXI-281 unknown sheet name (defensive soft-skip)"
                );
                skipped_procedures.push(SkippedRow {
                    sheet: excel_proc.sheet_month.clone(),
                    row_number: excel_proc.source_row,
                    reason: SkipReason::UnknownSheetName,
                });
                procedures_skipped += 1;
                continue;
            };
            if procedure_date.month() != expected_month {
                tracing::warn!(
                    target: BACKEND,
                    sheet = %excel_proc.sheet_month,
                    row = excel_proc.source_row,
                    "EXI-281 procedure_date month does not match sheet"
                );
                skipped_procedures.push(SkippedRow {
                    sheet: excel_proc.sheet_month.clone(),
                    row_number: excel_proc.source_row,
                    reason: SkipReason::DateOutsideSheetMonth {
                        date: procedure_date.format("%Y-%m-%d").to_string(),
                    },
                });
                procedures_skipped += 1;
                continue;
            }

            // (6) Build the candidate.
            candidates.push(ProcedureCandidate {
                patient_id,
                fund_id,
                procedure_type_id,
                procedure_date,
                billed_amount: excel_proc.amount,
                payment_method: excel_proc.payment_method.clone(),
                confirmed_payment_date,
                paid_amount: excel_proc.paid_amount,
                awaited_amount: excel_proc.awaited_amount,
            });
        }

        let procedures = ProcedureOrchestrationService::prepare_batch(candidates);
        let tracked_patients = self
            .procedure_orchestration
            .patient_tracking_updates(&procedures, &new_patients)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "Failed to compute patient tracking");
                ExcelImportError::ImportFailed
            })?;

        // ── Step 5: Writes — all of them, or none (EXI-175) ──────────────────
        let procedures_created = procedures.len() as u32;
        let patients_written = !new_patients.is_empty() || !tracked_patients.is_empty();
        let funds_written = !new_funds.is_empty();
        let deleted = Arc::new(AtomicU64::new(0));
        let deleted_in_run = deleted.clone();

        self.transaction_manager
            .run(Box::new(move |uow| {
                Box::pin(async move {
                    for patient in &new_patients {
                        uow.insert_patient(patient).await?;
                    }
                    for fund in &new_funds {
                        uow.insert_fund(fund).await?;
                    }
                    for month in &months_to_clear {
                        let count = uow.delete_procedures_of_month(month).await?;
                        deleted_in_run.fetch_add(count, Ordering::Relaxed);
                    }
                    for procedure in &procedures {
                        uow.insert_procedure(procedure).await?;
                    }
                    for patient in &tracked_patients {
                        uow.update_patient(patient).await?;
                    }
                    Ok(())
                })
            }))
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "Excel import unit of work failed");
                ExcelImportError::ImportFailed
            })?;

        if patients_written {
            self.patient_service.notify_patients_updated();
        }
        if funds_written {
            self.fund_service.notify_funds_updated();
        }
        let procedures_deleted = deleted.load(Ordering::Relaxed) as u32;
        if procedures_deleted > 0 || procedures_created > 0 {
            self.procedure_service.notify_procedures_updated();
        }

        tracing::info!(
            target: BACKEND,
            created = procedures_created,
            deleted = procedures_deleted,
            skipped = procedures_skipped,
            skip_report_entries = skipped_procedures.len(),
            "Procedures created"
        );

        Ok(ImportExecutionResult {
            patients_created,
            patients_reused,
            funds_created,
            funds_reused,
            procedures_created,
            procedures_skipped,
            procedures_deleted,
            blocked_months,
            skipped_procedures,
        })
    }
}

#[cfg(test)]
#[path = "orchestrator_tests.rs"]
mod tests;
