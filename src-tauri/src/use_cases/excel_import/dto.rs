//! Types the core and the command adapters both use: they live in the core (B47).

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::context::bank::BankEntryType;
use crate::context::procedure::ProcedureStatus;
use crate::use_cases::excel_import::excel_codec::{
    ExcelFund, ExcelPatient, ExcelProcedure, ParsedExcelData, ParsingIssues, RowSsn, SkippedRow,
    UnreadSheet, UnreadSheetReason, CANONICAL_SHEET_MONTH,
};

/// Parsed Excel file with metadata (total record count)
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct ParseExcelResponse {
    pub patients: Vec<ExcelPatient>,
    /// EXI-035 — false when the monthly rows gave the patients.
    pub patients_listed: bool,
    pub row_ssns: Vec<RowSsn>,
    pub funds: Vec<ExcelFund>,
    pub procedures: Vec<ExcelProcedure>,
    /// The sheets with a row to import, in month order: what the user selects from (EXI-270).
    pub sheets: Vec<String>,
    pub total_records: u32,
    pub parsing_issues: ParsingIssues,
}

impl From<ParsedExcelData> for ParseExcelResponse {
    fn from(data: ParsedExcelData) -> Self {
        let total_records = (data.patients.len() + data.funds.len() + data.procedures.len()) as u32;
        let sheets = CANONICAL_SHEET_MONTH
            .iter()
            .map(|(sheet, _)| *sheet)
            .filter(|sheet| data.procedures.iter().any(|row| row.sheet_month == *sheet))
            .map(str::to_string)
            .collect();
        ParseExcelResponse {
            sheets,
            patients: data.patients,
            patients_listed: data.patients_listed,
            row_ssns: data.row_ssns,
            funds: data.funds,
            procedures: data.procedures,
            total_records,
            parsing_issues: data.parsing_issues,
        }
    }
}

/// One amount of the selected sheets, with the id the mapping names it by.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct AmountToMap {
    pub procedure_type_tmp_id: String,
    /// In thousandths of a euro.
    pub amount: i64,
    /// EXI-252 — the type chosen for this amount at an earlier import, else the reserved type.
    pub proposed_type_id: String,
}

/// The amounts the user maps before an import, each with its proposed type.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct AmountsToMap {
    pub amounts: Vec<AmountToMap>,
    /// EXI-231 — when false, this import saves no mapping.
    pub saved_mappings_read: bool,
}

/// Why the month of a selected sheet was not imported (EXI-210).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum RefusedSheetReason {
    /// It holds a payment, a write-off or a blocking status (EXI-160 to EXI-162).
    MonthBlocked,
    /// No row of the sheet was accepted (EXI-172).
    NoAcceptedRow,
    /// The workbook lists several sheets for the month (EXI-015).
    SeveralSheets,
    /// The sheet has no header row (EXI-016).
    NoHeaderRow,
}

impl From<&UnreadSheetReason> for RefusedSheetReason {
    fn from(reason: &UnreadSheetReason) -> Self {
        match reason {
            UnreadSheetReason::SeveralSheets { .. } => Self::SeveralSheets,
            UnreadSheetReason::NoHeaderRow { .. } => Self::NoHeaderRow,
        }
    }
}

/// A selected sheet whose month was not imported.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct RefusedSheet {
    /// Canonical sheet name, as in `ExcelProcedure.sheet_month`.
    pub sheet: String,
    pub reason: RefusedSheetReason,
}

/// What the import would do to a sheet's month, told before it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct SheetToImport {
    /// Canonical sheet name, as in `ExcelProcedure.sheet_month`.
    pub sheet: String,
    /// EXI-168 — why its month would be left as it is; none when it would be imported.
    pub refused: Option<RefusedSheetReason>,
    /// EXI-173 — the recorded procedures its import would delete.
    pub procedures_to_delete: u32,
}

/// The sheets asked about, in the order asked, and what they delete together.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct SheetsToImport {
    pub sheets: Vec<SheetToImport>,
    pub procedures_to_delete: u32,
}

/// What holds a blocking procedure, so what the user undoes (EXI-164).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind")]
pub enum ProcedureHold {
    /// EXI-166 — the refund of another procedure of its fund payment group.
    OtherRefund {
        #[specta(type = String)]
        date: NaiveDate,
        amount: i64,
        patient_name: Option<String>,
    },
    /// Its own refund.
    Refund {
        #[specta(type = String)]
        date: NaiveDate,
        amount: i64,
    },
    WriteOff {
        #[specta(type = String)]
        date: NaiveDate,
    },
    /// The bank entry that pays it, or settles its fund payment group.
    BankEntry {
        #[specta(type = String)]
        date: NaiveDate,
        amount: i64,
        entry_type: BankEntryType,
    },
    FundPayment {
        #[specta(type = String)]
        date: NaiveDate,
        amount: i64,
        fund_name: Option<String>,
        /// EXI-167 — its procedures dated outside the blocked month.
        other_month_procedures: u32,
    },
}

/// EXI-163 — a recorded procedure that blocks its month.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct BlockingProcedure {
    pub procedure_id: String,
    #[specta(type = String)]
    pub procedure_date: NaiveDate,
    pub patient_name: Option<String>,
    pub billed_amount: i64,
    pub payment_status: ProcedureStatus,
    /// In the order to undo them; empty when its status alone blocks.
    pub holds: Vec<ProcedureHold>,
}

/// A month the import left as it was, with what blocks it (EXI-220).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct BlockedMonth {
    /// Canonical sheet name, as in `ExcelProcedure.sheet_month`.
    pub sheet: String,
    /// YYYY-MM.
    pub month: String,
    pub procedures: Vec<BlockingProcedure>,
}

/// EXI-212 — what an import left out, each counted once.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct LeftOut {
    /// The months it refused.
    pub months: u32,
    /// The lines its report lists, those of a refused month included.
    pub lines: u32,
    /// The columns it did not read (EXI-018).
    pub columns: u32,
}

/// EXI-213 — how an import ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum ImportOutcome {
    /// Nothing was left out.
    Complete,
    Partial,
    /// It refused months and imported none.
    NoMonthImported,
}

/// Result of a completed Excel import execution
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct ImportExecutionResult {
    pub outcome: ImportOutcome,
    pub left_out: LeftOut,
    pub patients_created: u32,
    pub patients_reused: u32,
    pub funds_created: u32,
    pub funds_reused: u32,
    pub procedures_created: u32,
    /// Counter of the rows the import skipped (EXI-210): a row of an
    /// unselected sheet is only counted; every other one is also itemised in
    /// `skipped_rows` below.
    pub procedures_skipped: u32,
    pub procedures_deleted: u32,
    /// EXI-210 — the selected sheets whose month was imported.
    pub months_imported: u32,
    /// EXI-210 — every other selected sheet, and those the parse skipped whole
    /// or did not read (EXI-211), in month order, with why the month was left as it was.
    pub refused_sheets: Vec<RefusedSheet>,
    /// EXI-220 — the blocked months among them, in month order.
    pub blocked_months: Vec<BlockedMonth>,
    /// EXI-220 — the monthly sheets the workbook does not list, as the parse found.
    pub missing_sheets: Vec<String>,
    /// EXI-220 — the months of which no row was read, in month order.
    pub unread_sheets: Vec<UnreadSheet>,
    /// EXI-220 — the lines the parse skipped, and every row of a selected sheet the import
    /// left out (EXI-290), by sheet in month order, then by row.
    pub skipped_rows: Vec<SkippedRow>,
}

#[cfg(test)]
#[path = "dto_tests.rs"]
mod tests;
