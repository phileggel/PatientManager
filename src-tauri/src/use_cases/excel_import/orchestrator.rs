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
use crate::use_cases::excel_import::report::{left_out, merge_skipped_rows, outcome};
use crate::use_cases::excel_import::row_gates::{workbook_year, ReadRows, RowGates};
use crate::use_cases::excel_import::sheets_to_import::check_deletions;
use crate::use_cases::excel_import::uow::ExcelImportTransactionManager;
use crate::use_cases::excel_import::workbook_patients::resolve_patients;

/// The funds of a workbook: each `temp_id` with its id, and the ones to create.
struct ResolvedFunds {
    ids: HashMap<String, String>,
    new: Vec<Fund>,
    reused: u32,
}

/// A month the import replaces, and the sheet it is replaced with.
pub(super) struct MonthToReplace {
    pub sheet: String,
    /// YYYY-MM.
    pub month: String,
}

/// What a workbook comes to once read against what is recorded: nothing is written yet.
pub(super) struct ImportPlan {
    new_patients: Vec<Patient>,
    patients_reused: u32,
    new_funds: Vec<Fund>,
    funds_reused: u32,
    rows: ReadRows,
    pub months_to_replace: Vec<MonthToReplace>,
    pub refused_sheets: Vec<RefusedSheet>,
    blocked_months: Vec<BlockedMonth>,
}

/// The selected sheets, once the rows are read: every one is in one of the two.
struct SortedSheets {
    /// EXI-170
    months_to_replace: Vec<MonthToReplace>,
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

/// EXI-211 — the months the parse refuses: those it did not read, and the sheets with no
/// row kept and at least one reported as skipped.
fn sheets_refused_at_parse(parsed: &ParseExcelResponse) -> HashMap<String, RefusedSheetReason> {
    let issues = &parsed.parsing_issues;
    let skipped_whole = issues
        .skipped_rows
        .iter()
        .filter(|row| row.reason.is_about_a_row())
        .map(|row| &row.sheet)
        .filter(|sheet| sheet_nominal_month(sheet).is_some())
        .filter(|sheet| !parsed.procedures.iter().any(|p| p.sheet_month == **sheet))
        .map(|sheet| (sheet.clone(), RefusedSheetReason::NoAcceptedRow));
    let unread = issues
        .unread_sheets
        .iter()
        .map(|sheet| (sheet.month.clone(), (&sheet.reason).into()));
    skipped_whole.chain(unread).collect()
}

/// A sheet with an accepted row has its month replaced; any other is refused
/// (EXI-172), as is one the parse refuses (EXI-211).
fn sort_sheets(
    selected_sheets: &[String],
    refused_at_parse: HashMap<String, RefusedSheetReason>,
    accepted_sheets: &HashSet<String>,
    blocked_sheets: &HashMap<String, String>,
    year: Option<i32>,
) -> SortedSheets {
    let mut sorted = SortedSheets {
        months_to_replace: Vec::new(),
        refused: Vec::new(),
    };
    for sheet in selected_sheets {
        if refused_at_parse.contains_key(sheet) {
            continue;
        }
        let month = month_key(sheet, year).filter(|_| accepted_sheets.contains(sheet));
        if let Some(month) = month {
            sorted.months_to_replace.push(MonthToReplace {
                sheet: sheet.clone(),
                month,
            });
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
    sorted.refused.extend(
        refused_at_parse
            .into_iter()
            .map(|(sheet, reason)| RefusedSheet { sheet, reason }),
    );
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
    /// accepted (EXI-172). It is refused when it deletes more than `confirmed_deletions` says
    /// for the sheet (EXI-174).
    pub async fn execute_import(
        &self,
        parsed_data: ParseExcelResponse,
        procedure_type_mapping: HashMap<String, String>,
        selected_sheets: Vec<String>,
        confirmed_deletions: HashMap<String, u32>,
    ) -> Result<ImportExecutionResult, ExcelImportError> {
        tracing::debug!(
            target: BACKEND,
            patients = parsed_data.patients.len(),
            funds = parsed_data.funds.len(),
            procedures = parsed_data.procedures.len(),
            "Starting Excel import execution"
        );

        self.check_mapped_types(&procedure_type_mapping).await?;

        let ImportPlan {
            new_patients,
            patients_reused,
            new_funds,
            funds_reused,
            rows,
            months_to_replace,
            refused_sheets,
            blocked_months,
        } = self
            .plan(&parsed_data, &procedure_type_mapping, &selected_sheets)
            .await?;
        let patients_created = new_patients.len() as u32;
        let funds_created = new_funds.len() as u32;
        let months_imported = months_to_replace.len() as u32;

        // Nothing is read when the import neither replaces a month nor creates a procedure.
        let recorded = if months_to_replace.is_empty() && rows.candidates.is_empty() {
            Vec::new()
        } else {
            self.recorded_procedures().await?
        };
        // Counted before the unit of work, as every read of an import (ADR-003): one window writes.
        check_deletions(&months_to_replace, &recorded, &confirmed_deletions)?;
        let months_to_clear: Vec<String> = (months_to_replace.into_iter())
            .map(|replaced| replaced.month)
            .collect();

        let procedures = prepare_batch(rows.candidates);
        let tracked_patients = self
            .tracked_patients(&recorded, &months_to_clear, &procedures, &new_patients)
            .await?;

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

        let skipped_rows =
            merge_skipped_rows(parsed_data.parsing_issues.skipped_rows, rows.skipped);
        let left_out = left_out(
            &refused_sheets,
            &skipped_rows,
            &parsed_data.sheets,
            &selected_sheets,
        );

        Ok(ImportExecutionResult {
            outcome: outcome(left_out, months_imported),
            left_out,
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
            unread_sheets: parsed_data.parsing_issues.unread_sheets,
            skipped_rows,
        })
    }

    /// Reads the workbook against what is recorded: its patients and funds, then the months of
    /// the selected sheets and their rows. The import and what is told before it share it.
    pub(super) async fn plan(
        &self,
        parsed: &ParseExcelResponse,
        type_mapping: &HashMap<String, String>,
        selected_sheets: &[String],
    ) -> Result<ImportPlan, ExcelImportError> {
        let recorded_patients = self.recorded_patients(&parsed.patients).await?;
        let patients = resolve_patients(parsed, &recorded_patients)?;
        let funds = self.resolve_funds(&parsed.funds).await?;

        let year = workbook_year(&parsed.procedures);
        let blocked_months = self.blocked_months(selected_sheets, year).await?;
        let blocked_sheets = month_of_each_sheet(&blocked_months);
        let rows = RowGates {
            selected_sheets,
            blocked_sheets: &blocked_sheets,
            workbook_year: year,
            patients: &patients.rows,
            funds: &funds.ids,
            type_mapping,
        }
        .read(parsed);
        let sorted = sort_sheets(
            selected_sheets,
            sheets_refused_at_parse(parsed),
            &rows.accepted_sheets,
            &blocked_sheets,
            year,
        );

        Ok(ImportPlan {
            new_patients: patients.new,
            patients_reused: patients.reused,
            new_funds: funds.new,
            funds_reused: funds.reused,
            rows,
            months_to_replace: sorted.months_to_replace,
            refused_sheets: sorted.refused,
            blocked_months,
        })
    }

    /// EXI-151 — every mapped type exists, checked before any write.
    async fn check_mapped_types(
        &self,
        mapping: &HashMap<String, String>,
    ) -> Result<(), ExcelImportError> {
        let mut mapped_types: Vec<&String> = mapping.values().collect();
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

    /// The patients recorded before the import, that the workbook's are compared with
    /// (EXI-080).
    async fn recorded_patients(
        &self,
        workbook: &[ExcelPatient],
    ) -> Result<Vec<Patient>, ExcelImportError> {
        if workbook.is_empty() {
            return Ok(Vec::new());
        }
        self.patient_service.get_all_patients().await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "Failed to read the recorded patients");
            ExcelImportError::ImportFailed
        })
    }

    /// Every procedure recorded before the import.
    pub(super) async fn recorded_procedures(&self) -> Result<Vec<Procedure>, ExcelImportError> {
        (self.procedure_service.read_all_procedures().await).map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "Failed to read the recorded procedures");
            ExcelImportError::ImportFailed
        })
    }

    /// The patients whose latest procedure the import moves (EXI-190), found among every
    /// procedure recorded before it.
    async fn tracked_patients(
        &self,
        recorded: &[Procedure],
        months_to_clear: &[String],
        created: &[Procedure],
        new_patients: &[Patient],
    ) -> Result<Vec<Patient>, ExcelImportError> {
        if months_to_clear.is_empty() && created.is_empty() {
            return Ok(Vec::new());
        }
        patient_tracking_updates(
            &self.patient_service,
            recorded,
            months_to_clear,
            created,
            new_patients,
        )
        .await
        .map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "Failed to compute patient tracking");
            ExcelImportError::ImportFailed
        })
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
