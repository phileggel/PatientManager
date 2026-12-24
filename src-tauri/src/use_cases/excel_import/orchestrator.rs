use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use crate::context::fund::{same_funds, Fund, FundService};
use crate::context::patient::{Patient, PatientService};
use crate::context::procedure::{
    Procedure, ProcedureError, ProcedureService, ProcedureTypeService,
};
use crate::shared::logger::BACKEND;
use crate::use_cases::excel_import::blocked_months::BlockedMonthReader;
use crate::use_cases::excel_import::dto::{
    BlockedMonth, ImportExecutionResult, ParseExcelResponse, RefusedSheet, RefusedSheetReason,
};
use crate::use_cases::excel_import::error::ExcelImportError;
use crate::use_cases::excel_import::excel_codec::{sheet_nominal_month, ExcelFund, ExcelPatient};
use crate::use_cases::excel_import::procedure_batch::{patient_tracking_updates, prepare_batch};
use crate::use_cases::excel_import::report::merge_skipped_rows;
use crate::use_cases::excel_import::row_gates::{workbook_year, RowGates, DEFAULT_TYPE_ID};
use crate::use_cases::excel_import::uow::ExcelImportTransactionManager;

/// The patients of a workbook: each `temp_id` with its id, and the ones to create.
struct ResolvedPatients {
    ids: HashMap<String, String>,
    new: Vec<Patient>,
    reused: u32,
}

/// The funds of a workbook: each `temp_id` with its id, and the ones to create.
struct ResolvedFunds {
    ids: HashMap<String, String>,
    new: Vec<Fund>,
    reused: u32,
}

/// The selected sheets, once the rows are read: every one is in one of the two.
struct SortedSheets {
    /// EXI-170 — the months (YYYY-MM) to replace.
    months_to_clear: Vec<String>,
    /// EXI-210
    refused: Vec<RefusedSheet>,
}

/// Everything an import writes.
struct ImportWrites {
    new_patients: Vec<Patient>,
    new_funds: Vec<Fund>,
    months_to_clear: Vec<String>,
    procedures: Vec<Procedure>,
    tracked_patients: Vec<Patient>,
}

/// The month (YYYY-MM) a sheet holds in the workbook's year (EXI-282).
fn month_key(sheet: &str, year: Option<i32>) -> Option<String> {
    Some(format!("{:04}-{:02}", year?, sheet_nominal_month(sheet)?))
}

/// The blocked sheets, each with its month.
fn month_of_each_sheet(blocked_months: &[BlockedMonth]) -> HashMap<String, String> {
    blocked_months
        .iter()
        .map(|blocked| (blocked.sheet.clone(), blocked.month.clone()))
        .collect()
}

/// EXI-211 — the monthly sheets with no row kept by the parse and at least one it
/// reports as skipped.
fn sheets_skipped_whole(parsed: &ParseExcelResponse) -> HashSet<String> {
    parsed
        .parsing_issues
        .skipped_rows
        .iter()
        .map(|row| &row.sheet)
        .filter(|sheet| sheet_nominal_month(sheet).is_some())
        .filter(|sheet| !parsed.procedures.iter().any(|p| p.sheet_month == **sheet))
        .cloned()
        .collect()
}

/// A sheet with an accepted row has its month replaced; any other is refused
/// (EXI-172), as is one the parse skipped whole (EXI-211).
fn sort_sheets(
    selected_sheets: &[String],
    skipped_whole: HashSet<String>,
    accepted_sheets: &HashSet<String>,
    blocked_sheets: &HashMap<String, String>,
    year: Option<i32>,
) -> SortedSheets {
    let mut sorted = SortedSheets {
        months_to_clear: Vec::new(),
        refused: Vec::new(),
    };
    for sheet in selected_sheets {
        if skipped_whole.contains(sheet) {
            continue;
        }
        let month = month_key(sheet, year).filter(|_| accepted_sheets.contains(sheet));
        if let Some(month) = month {
            sorted.months_to_clear.push(month);
            continue;
        }
        sorted.refused.push(RefusedSheet {
            sheet: sheet.clone(),
            reason: if blocked_sheets.contains_key(sheet) {
                RefusedSheetReason::MonthBlocked
            } else {
                RefusedSheetReason::NoAcceptedRow
            },
        });
    }
    sorted
        .refused
        .extend(skipped_whole.into_iter().map(|sheet| RefusedSheet {
            sheet,
            reason: RefusedSheetReason::NoAcceptedRow,
        }));
    sorted
        .refused
        .sort_by_key(|refused| sheet_nominal_month(&refused.sheet));
    sorted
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
    blocked_month_reader: BlockedMonthReader,
    transaction_manager: Arc<dyn ExcelImportTransactionManager>,
}

impl ExcelImportOrchestrator {
    pub fn new(
        patient_service: Arc<PatientService>,
        fund_service: Arc<FundService>,
        procedure_service: Arc<ProcedureService>,
        procedure_type_service: Arc<ProcedureTypeService>,
        blocked_month_reader: BlockedMonthReader,
        transaction_manager: Arc<dyn ExcelImportTransactionManager>,
    ) -> Self {
        Self {
            patient_service,
            fund_service,
            procedure_service,
            procedure_type_service,
            blocked_month_reader,
            transaction_manager,
        }
    }

    /// Execute the full import: resolve patients, funds, then create procedures.
    ///
    /// `procedure_type_mapping` maps `procedure_type_tmp_id → procedure_type_id`.
    /// `selected_sheets` is the list of canonical sheet names (`"Jan"`, `"Fév"`, …)
    /// the user chose to import (EXI-270 — sheet-based selection).
    /// The month of a selected sheet is replaced, in the same unit of work as every
    /// creation (EXI-175), unless it is blocked (EXI-160) or no row of the sheet is
    /// accepted (EXI-172).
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

        self.check_mapped_types(&procedure_type_mapping).await?;

        let ResolvedPatients {
            ids: patients_map,
            new: new_patients,
            reused: patients_reused,
        } = self.resolve_patients(&parsed_data.patients).await?;
        let patients_created = new_patients.len() as u32;

        let ResolvedFunds {
            ids: funds_map,
            new: new_funds,
            reused: funds_reused,
        } = self.resolve_funds(&parsed_data.funds).await?;
        let funds_created = new_funds.len() as u32;

        // ── The selected sheets' months, then the rows ───────────────────────
        let year = workbook_year(&parsed_data.procedures);
        let blocked_months = self.blocked_months(&selected_sheets, year).await?;
        let blocked_sheets = month_of_each_sheet(&blocked_months);
        let rows = RowGates {
            selected_sheets: &selected_sheets,
            blocked_sheets: &blocked_sheets,
            workbook_year: year,
            patients: &patients_map,
            funds: &funds_map,
            type_mapping: &procedure_type_mapping,
        }
        .read(&parsed_data);

        let SortedSheets {
            months_to_clear,
            refused: refused_sheets,
        } = sort_sheets(
            &selected_sheets,
            sheets_skipped_whole(&parsed_data),
            &rows.accepted_sheets,
            &blocked_sheets,
            year,
        );
        let months_imported = months_to_clear.len() as u32;

        let procedures = prepare_batch(rows.candidates);
        let tracked_patients = patient_tracking_updates(
            &self.patient_service,
            &procedures,
            &new_patients,
        )
        .await
        .map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "Failed to compute patient tracking");
            ExcelImportError::ImportFailed
        })?;

        let procedures_created = procedures.len() as u32;
        let patients_written = !new_patients.is_empty() || !tracked_patients.is_empty();
        let procedures_deleted = self
            .write(ImportWrites {
                new_patients,
                new_funds,
                months_to_clear,
                procedures,
                tracked_patients,
            })
            .await?;

        if patients_written {
            self.patient_service.notify_patients_updated();
        }
        if funds_created > 0 {
            self.fund_service.notify_funds_updated();
        }
        if procedures_deleted > 0 || procedures_created > 0 {
            self.procedure_service.notify_procedures_updated();
        }

        tracing::info!(
            target: BACKEND,
            created = procedures_created,
            deleted = procedures_deleted,
            skipped = rows.skipped_count,
            skip_report_entries = rows.skipped.len(),
            months_imported,
            refused_sheets = refused_sheets.len(),
            "Procedures created"
        );

        Ok(ImportExecutionResult {
            patients_created,
            patients_reused,
            funds_created,
            funds_reused,
            procedures_created,
            procedures_skipped: rows.skipped_count,
            procedures_deleted,
            months_imported,
            refused_sheets,
            blocked_months,
            missing_sheets: parsed_data.parsing_issues.missing_sheets,
            skipped_rows: merge_skipped_rows(parsed_data.parsing_issues.skipped_rows, rows.skipped),
        })
    }

    /// EXI-151 — every mapped type exists, checked before any write.
    async fn check_mapped_types(
        &self,
        mapping: &HashMap<String, String>,
    ) -> Result<(), ExcelImportError> {
        let mut mapped_types: Vec<&String> = mapping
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
        Ok(())
    }

    /// EXI-080 — each patient of the workbook, found or to create.
    async fn resolve_patients(
        &self,
        excel_patients: &[ExcelPatient],
    ) -> Result<ResolvedPatients, ExcelImportError> {
        let mut ids: HashMap<String, String> = HashMap::new();
        let mut reused = 0u32;
        let mut new: Vec<Patient> = Vec::new();

        for excel_patient in excel_patients {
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
                reused += 1;
                ids.insert(excel_patient.temp_id.clone(), existing.id);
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
            ids.insert(excel_patient.temp_id.clone(), patient.id.clone());
            new.push(patient);
        }
        tracing::info!(target: BACKEND, created = new.len(), reused, "Patients resolved");
        Ok(ResolvedPatients { ids, new, reused })
    }

    /// Each fund of the workbook, found or to create.
    async fn resolve_funds(
        &self,
        excel_funds: &[ExcelFund],
    ) -> Result<ResolvedFunds, ExcelImportError> {
        let mut ids: HashMap<String, String> = HashMap::new();
        let mut reused = 0u32;
        let mut new: Vec<Fund> = Vec::new();

        let recorded = self.fund_service.read_all_funds().await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "Failed to read the recorded funds");
            ExcelImportError::ImportFailed
        })?;

        // EXI-090 — a recorded fund that is the same, else the one an earlier row creates.
        for excel_fund in excel_funds {
            let temp_id = excel_fund.temp_id.clone();
            let identifier = &excel_fund.fund_identifier;
            if let Some(existing) = same_funds(&recorded, identifier).first() {
                reused += 1;
                ids.insert(temp_id, existing.id.clone());
                continue;
            }
            if let Some(planned) = same_funds(&new, identifier).first() {
                ids.insert(temp_id, planned.id.clone());
                continue;
            }
            let fund = Fund::new_with_temp_id(
                identifier.clone(),
                excel_fund.fund_name.clone(),
                temp_id.clone(),
            )
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "Invalid fund in the workbook");
                ExcelImportError::FundInvalid
            })?;
            ids.insert(temp_id, fund.id.clone());
            new.push(fund);
        }
        tracing::info!(target: BACKEND, created = new.len(), reused, "Funds resolved");
        Ok(ResolvedFunds { ids, new, reused })
    }

    /// The selected sheets whose month is blocked (EXI-160 to EXI-162), in month order,
    /// each with what blocks it. None without a workbook year (EXI-171).
    async fn blocked_months(
        &self,
        selected_sheets: &[String],
        year: Option<i32>,
    ) -> Result<Vec<BlockedMonth>, ExcelImportError> {
        let months: BTreeMap<String, &String> = selected_sheets
            .iter()
            .filter_map(|sheet| Some((month_key(sheet, year)?, sheet)))
            .collect();
        let keys: Vec<String> = months.keys().cloned().collect();
        let mut blocking = self.blocked_month_reader.read(&keys).await?;
        Ok(months
            .into_iter()
            .filter_map(|(month, sheet)| {
                let procedures = blocking.remove(&month)?;
                tracing::warn!(
                    target: BACKEND,
                    month = %month,
                    sheet = %sheet,
                    blocking = procedures.len(),
                    "Month blocked"
                );
                Some(BlockedMonth {
                    sheet: sheet.clone(),
                    month,
                    procedures,
                })
            })
            .collect())
    }

    /// Writes all of it, or nothing (EXI-175); returns how many procedures it deleted.
    async fn write(&self, writes: ImportWrites) -> Result<u32, ExcelImportError> {
        let deleted = Arc::new(AtomicU64::new(0));
        let deleted_in_run = deleted.clone();
        self.transaction_manager
            .run(Box::new(move |uow| {
                Box::pin(async move {
                    for patient in &writes.new_patients {
                        uow.insert_patient(patient).await?;
                    }
                    for fund in &writes.new_funds {
                        uow.insert_fund(fund).await?;
                    }
                    for month in &writes.months_to_clear {
                        let count = uow.delete_procedures_of_month(month).await?;
                        deleted_in_run.fetch_add(count, Ordering::Relaxed);
                    }
                    for procedure in &writes.procedures {
                        uow.insert_procedure(procedure).await?;
                    }
                    for patient in &writes.tracked_patients {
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
        Ok(deleted.load(Ordering::Relaxed) as u32)
    }
}

#[cfg(test)]
#[path = "orchestrator_tests.rs"]
mod tests;
