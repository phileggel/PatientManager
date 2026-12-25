//! The amounts the user maps to a procedure type before an import, each with its proposed type.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::context::procedure::ProcedureType;
use crate::shared::import_memory::{
    ExcelAmountMapping, ExcelAmountMappingRepository, SaveExcelAmountMappingRequest,
};
use crate::shared::logger::BACKEND;
use crate::use_cases::excel_import::dto::{AmountToMap, AmountsToMap};
use crate::use_cases::excel_import::error::ExcelImportError;
use crate::use_cases::excel_import::excel_codec::ExcelProcedure;

/// The step of the import where the user maps each amount to a procedure type.
pub struct AmountMappingOrchestrator {
    saved_mappings: Arc<dyn ExcelAmountMappingRepository>,
}

impl AmountMappingOrchestrator {
    pub fn new(saved_mappings: Arc<dyn ExcelAmountMappingRepository>) -> Self {
        Self { saved_mappings }
    }

    /// The amounts of the selected sheets, with the types the saved mappings propose.
    /// Mappings that cannot be read do not stop the import: every amount is proposed the
    /// reserved type, and the answer says that this import must save none (EXI-231).
    pub async fn read_amounts_to_map(
        &self,
        procedures: &[ExcelProcedure],
        selected_sheets: &[String],
    ) -> AmountsToMap {
        let (saved, saved_mappings_read) = match self.saved_mappings.find_all().await {
            Ok(saved) => (saved, true),
            Err(e) => {
                tracing::error!(target: BACKEND, err = ?e, "Saved amount mappings could not be read");
                (Vec::new(), false)
            }
        };
        AmountsToMap {
            amounts: amounts_to_map(procedures, selected_sheets, &saved),
            saved_mappings_read,
        }
    }

    /// Saves the user's choices for the next imports (EXI-230).
    pub async fn save_mappings(
        &self,
        mappings: Vec<SaveExcelAmountMappingRequest>,
    ) -> Result<(), ExcelImportError> {
        self.saved_mappings
            .save_mappings(mappings)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "Failed to save excel amount mappings");
                ExcelImportError::DatabaseError
            })
    }
}

/// The distinct amounts of the selected sheets, in the rows' order: by sheet in month
/// order, then by row. An amount only another sheet holds is not asked for, since its rows
/// are not imported (EXI-110).
fn amounts_to_map(
    procedures: &[ExcelProcedure],
    selected_sheets: &[String],
    saved: &[ExcelAmountMapping],
) -> Vec<AmountToMap> {
    let saved_types: HashMap<i64, &str> = (saved.iter())
        .map(|mapping| (mapping.amount, mapping.procedure_type_id.as_str()))
        .collect();
    let mut seen: HashSet<&str> = HashSet::new();
    procedures
        .iter()
        .filter(|row| selected_sheets.contains(&row.sheet_month))
        .filter(|row| seen.insert(&row.procedure_type_tmp_id))
        .map(|row| AmountToMap {
            procedure_type_tmp_id: row.procedure_type_tmp_id.clone(),
            amount: row.amount,
            proposed_type_id: (saved_types.get(&row.amount))
                .map_or(ProcedureType::RESERVED_ID, |type_id| *type_id)
                .to_string(),
        })
        .collect()
}

#[cfg(test)]
#[path = "amounts_to_map_tests.rs"]
pub(super) mod tests;
