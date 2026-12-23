//! The amounts the user maps to a procedure type before an import.

use std::collections::HashSet;

use crate::use_cases::excel_import::dto::AmountToMap;
use crate::use_cases::excel_import::excel_codec::ExcelProcedure;

/// The distinct amounts of the selected sheets, in the rows' order: by sheet in month
/// order, then by row. An amount only another sheet holds is not asked for, since its rows
/// are not imported (EXI-110).
pub fn amounts_to_map(
    procedures: &[ExcelProcedure],
    selected_sheets: &[String],
) -> Vec<AmountToMap> {
    let mut seen: HashSet<&str> = HashSet::new();
    procedures
        .iter()
        .filter(|row| selected_sheets.contains(&row.sheet_month))
        .filter(|row| seen.insert(&row.procedure_type_tmp_id))
        .map(|row| AmountToMap {
            procedure_type_tmp_id: row.procedure_type_tmp_id.clone(),
            amount: row.amount,
        })
        .collect()
}

#[cfg(test)]
#[path = "amounts_to_map_tests.rs"]
pub(super) mod tests;
