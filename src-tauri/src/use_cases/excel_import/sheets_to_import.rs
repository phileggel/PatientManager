//! What an import would do to the month of each sheet, told before it (EXI-168, EXI-173), and
//! the check that the user confirmed what it deletes (EXI-174).

use std::collections::HashMap;

use crate::context::procedure::{Procedure, ProcedureType};
use crate::shared::logger::BACKEND;
use crate::use_cases::excel_import::blocked_months::month_of;
use crate::use_cases::excel_import::dto::{ParseExcelResponse, SheetToImport, SheetsToImport};
use crate::use_cases::excel_import::error::ExcelImportError;
use crate::use_cases::excel_import::orchestrator::{ExcelImportOrchestrator, MonthToReplace};

/// How many recorded procedures the import of this month deletes: all of them (EXI-170).
fn recorded_in(month: &str, recorded: &[Procedure]) -> u32 {
    recorded.iter().filter(|p| month_of(p) == month).count() as u32
}

/// EXI-174 — no month loses more procedures than the user confirmed for its sheet; a sheet the
/// user was asked nothing about loses none.
pub(super) fn check_deletions(
    months: &[MonthToReplace],
    recorded: &[Procedure],
    confirmed: &HashMap<String, u32>,
) -> Result<(), ExcelImportError> {
    for MonthToReplace { sheet, month } in months {
        let deleted = recorded_in(month, recorded);
        if deleted > confirmed.get(sheet).copied().unwrap_or(0) {
            tracing::warn!(target: BACKEND, %month, deleted, "Import refused: deletion not confirmed");
            return Err(ExcelImportError::DeletionNotConfirmed);
        }
    }
    Ok(())
}

impl ExcelImportOrchestrator {
    /// EXI-168, EXI-173 — for each of these sheets, why the import would refuse its month, or how
    /// many recorded procedures it would delete. Without a mapping, every amount counts as mapped.
    pub async fn read_sheets_to_import(
        &self,
        parsed: &ParseExcelResponse,
        type_mapping: Option<HashMap<String, String>>,
        sheets: &[String],
    ) -> Result<SheetsToImport, ExcelImportError> {
        let type_mapping = type_mapping.unwrap_or_else(|| {
            let amounts = parsed
                .procedures
                .iter()
                .map(|row| &row.procedure_type_tmp_id);
            amounts
                .map(|id| (id.clone(), ProcedureType::RESERVED_ID.to_string()))
                .collect()
        });
        let plan = self.plan(parsed, &type_mapping, sheets).await?;
        let recorded = if plan.months_to_replace.is_empty() {
            Vec::new()
        } else {
            self.recorded_procedures().await?
        };

        let sheets: Vec<SheetToImport> = sheets
            .iter()
            .map(|sheet| SheetToImport {
                sheet: sheet.clone(),
                refused: (plan.refused_sheets.iter())
                    .find(|refused| refused.sheet == *sheet)
                    .map(|refused| refused.reason),
                procedures_to_delete: (plan.months_to_replace.iter())
                    .find(|replaced| replaced.sheet == *sheet)
                    .map_or(0, |replaced| recorded_in(&replaced.month, &recorded)),
            })
            .collect();
        Ok(SheetsToImport {
            procedures_to_delete: sheets.iter().map(|sheet| sheet.procedures_to_delete).sum(),
            sheets,
        })
    }
}

/// What a test of something else confirms: whatever each sheet deletes.
#[cfg(test)]
pub(super) fn every_deletion() -> HashMap<String, u32> {
    use crate::use_cases::excel_import::excel_codec::MONTHLY_SHEET_VARIATIONS;
    (MONTHLY_SHEET_VARIATIONS.iter())
        .map(|(sheet, _)| (sheet.to_string(), u32::MAX))
        .collect()
}
