//! Which rows of a workbook an import accepts, and why it leaves the others out.

use std::collections::{HashMap, HashSet};

use chrono::Datelike;

use crate::context::procedure::{ProcedureCandidate, ProcedureType};
use crate::shared::domain::iso_date::read_iso_date;
use crate::shared::logger::BACKEND;
use crate::use_cases::excel_import::dto::ParseExcelResponse;
use crate::use_cases::excel_import::excel_codec::{
    sheet_nominal_month, ExcelProcedure, SkipReason, SkippedRow,
};

/// The default type a mapping may hold (EXI-130). It has no row of its own.
pub(super) const DEFAULT_TYPE_ID: &str = "imported-from-excel";

/// The procedure type a mapped id is stored as: the default type becomes the
/// reserved type, every other id is kept (EXI-131).
fn stored_type_id(mapped: &str) -> String {
    if mapped == DEFAULT_TYPE_ID {
        ProcedureType::RESERVED_ID.to_string()
    } else {
        mapped.to_string()
    }
}

/// EXI-282 — the year most rows are dated in, the latest on a tie; `None` when no
/// row has a well-formed date (EXI-171).
pub(super) fn workbook_year(procedures: &[ExcelProcedure]) -> Option<i32> {
    let mut rows_per_year: HashMap<i32, usize> = HashMap::new();
    for date in procedures
        .iter()
        .filter_map(|p| read_iso_date(&p.procedure_date))
    {
        *rows_per_year.entry(date.year()).or_default() += 1;
    }
    rows_per_year
        .into_iter()
        .max_by_key(|(year, rows)| (*rows, *year))
        .map(|(year, _)| year)
}

/// What the rows are read against.
pub(super) struct RowGates<'a> {
    pub selected_sheets: &'a [String],
    /// Sheet → its month (YYYY-MM), for the blocked ones (EXI-160).
    pub blocked_sheets: &'a HashMap<String, String>,
    pub workbook_year: Option<i32>,
    /// `temp_id` → id of the patient, of the fund.
    pub patients: &'a HashMap<String, String>,
    pub funds: &'a HashMap<String, String>,
    pub type_mapping: &'a HashMap<String, String>,
}

/// The rows of a workbook once read against its gates.
#[derive(Default)]
pub(super) struct ReadRows {
    pub candidates: Vec<ProcedureCandidate>,
    /// The sheets at least one candidate comes from (EXI-172).
    pub accepted_sheets: HashSet<String>,
    /// Every row left out: those of `skipped`, and those of the sheets the user did
    /// not select, which are only counted (EXI-290).
    pub skipped_count: u32,
    pub skipped: Vec<SkippedRow>,
}

impl RowGates<'_> {
    pub(super) fn read(&self, parsed: &ParseExcelResponse) -> ReadRows {
        let mut rows = ReadRows::default();
        for row in &parsed.procedures {
            if !self.selected_sheets.contains(&row.sheet_month) {
                rows.skipped_count += 1;
                continue;
            }
            match self.accept(row) {
                Ok(candidate) => {
                    rows.candidates.push(candidate);
                    rows.accepted_sheets.insert(row.sheet_month.clone());
                }
                Err(reason) => {
                    // The code only: a reason may hold what the cell says.
                    tracing::debug!(
                        target: BACKEND,
                        sheet = %row.sheet_month,
                        row = row.source_row,
                        reason_code = reason.code(),
                        "Skipping procedure"
                    );
                    rows.skipped_count += 1;
                    rows.skipped.push(SkippedRow {
                        sheet: row.sheet_month.clone(),
                        row_number: row.source_row,
                        reason,
                    });
                }
            }
        }
        rows
    }

    /// The row's procedure, or the first cause that leaves it out, in EXI-180's order.
    fn accept(&self, row: &ExcelProcedure) -> Result<ProcedureCandidate, SkipReason> {
        if let Some(month) = self.blocked_sheets.get(&row.sheet_month) {
            return Err(SkipReason::MonthBlocked {
                month: month.clone(),
            });
        }
        let patient_id = self
            .patients
            .get(&row.patient_temp_id)
            .ok_or(SkipReason::PatientNotResolved)?;
        // EXI-150
        let procedure_type_id = self
            .type_mapping
            .get(&row.procedure_type_tmp_id)
            .map(|id| stored_type_id(id))
            .ok_or(SkipReason::UnmappedAmount { amount: row.amount })?;

        // EXI-280 — a payment date the parse could not read comes as typed, a short
        // year included (EXI-021).
        let procedure_date =
            read_iso_date(&row.procedure_date).ok_or_else(|| SkipReason::InvalidProcedureDate {
                value: row.procedure_date.clone(),
            })?;
        let confirmed_payment_date = row
            .confirmed_payment_date
            .as_deref()
            .filter(|raw| !raw.is_empty())
            .map(|raw| {
                read_iso_date(raw).ok_or_else(|| SkipReason::InvalidConfirmedPaymentDate {
                    value: raw.to_string(),
                })
            })
            .transpose()?;

        // EXI-281 — in the sheet's month of the workbook's year.
        let month = sheet_nominal_month(&row.sheet_month).ok_or(SkipReason::UnknownSheetName)?;
        if procedure_date.month() != month || Some(procedure_date.year()) != self.workbook_year {
            return Err(SkipReason::DateOutsideSheetMonth {
                date: procedure_date.format("%Y-%m-%d").to_string(),
            });
        }

        Ok(ProcedureCandidate {
            patient_id: patient_id.clone(),
            fund_id: row
                .fund_temp_id
                .as_ref()
                .and_then(|temp_id| self.funds.get(temp_id).cloned()),
            procedure_type_id,
            procedure_date,
            billed_amount: row.amount,
            payment_method: row.payment_method.clone(),
            confirmed_payment_date,
            paid_amount: row.paid_amount,
            awaited_amount: row.awaited_amount,
        })
    }
}

#[cfg(test)]
#[path = "row_gates_tests.rs"]
mod tests;
