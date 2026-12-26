//! The columns of a monthly sheet, the cells of one of its rows, and the procedure it gives.

use std::collections::HashMap;

use crate::context::fund::is_same_identifier;
use crate::shared::logger::BACKEND;
use crate::use_cases::excel_import::excel_codec as codec;
use crate::use_cases::excel_import::excel_codec::{
    convert_excel_date_to_iso, parse_text_date_to_iso, ExcelFund, ExcelProcedure, ParsingIssues,
    RowSsn, SkipReason, SkippedRow,
};

/// The cells of a monthly-sheet row the parse reads, as typed unless said.
struct RowCells {
    /// Trimmed (EXI-080).
    patient_name: String,
    /// Trimmed; empty for a patient without a fund.
    fund_identifier: String,
    amount_str: String,
    date: DateCell,
    payment_method: Option<String>,
    confirmed_payment_date: DateCell,
    paid_amount: Option<i64>,
    awaited_amount: Option<i64>,
}

/// The amount a cell's text gives, in thousandths of a euro. `None` for a text that
/// is no number: Rust also parses `inf` and `NaN`, and a cast would turn an amount
/// out of range into the largest `i64` (#1098).
fn thousandths(text: &str) -> Option<i64> {
    let amount = (text.parse::<f64>().ok()? * 1000.0).round();
    (amount.abs() < i64::MAX as f64).then_some(amount as i64)
}

impl RowCells {
    fn read(row: &[calamine::Data], idx: &ColIdx) -> Self {
        // EXI-080 — names are compared trimmed at their ends, then lowercased.
        let patient_name = row
            .get(idx.patient)
            .map(|c| c.to_string().trim().to_string())
            .unwrap_or_default();
        let fund_identifier_raw = row.get(idx.fund).map(|c| c.to_string()).unwrap_or_default();
        // Treat NO_FUND_PLACEHOLDER as no fund (patient without fund).
        let fund_identifier = match fund_identifier_raw.trim() {
            s if s.is_empty() || s == codec::NO_FUND_PLACEHOLDER => String::new(),
            id => id.to_string(),
        };
        let amount_str = row
            .get(idx.amount)
            .map(|c| c.to_string())
            .unwrap_or_default();
        let date = DateCell::read(row.get(idx.date));

        // Extract payment fields using dynamic indices
        let payment_method = row
            .get(idx.payment_method)
            .map(|c| c.to_string())
            .and_then(|s| {
                let trimmed = s.trim();
                if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed.to_string())
                }
            });
        let confirmed_payment_date = DateCell::read(row.get(idx.confirmed_payment_date));
        let paid_amount = row
            .get(idx.paid_amount)
            .and_then(|c| thousandths(c.to_string().trim()));
        let awaited_amount = row
            .get(idx.awaited_amount)
            .and_then(|c| thousandths(c.to_string().trim()));

        Self {
            patient_name,
            fund_identifier,
            amount_str,
            date,
            payment_method,
            confirmed_payment_date,
            paid_amount,
            awaited_amount,
        }
    }
}

/// A date cell of a row.
#[derive(Default)]
struct DateCell {
    /// Trimmed; empty for an empty cell.
    typed: String,
    /// `None` when the cell holds no valid date.
    iso: Option<String>,
}

impl DateCell {
    /// EXI-022 — a cell Excel holds as a date is one, and so is a text in a date's
    /// shape; digits alone, a text or a number, are none.
    fn read(cell: Option<&calamine::Data>) -> Self {
        use calamine::Data;
        let Some(cell) = cell else {
            return Self::default();
        };
        let typed = cell.to_string().trim().to_string();
        let iso = match cell {
            Data::DateTime(date) => convert_excel_date_to_iso(date),
            Data::DateTimeIso(date) => date.get(..10).and_then(parse_text_date_to_iso),
            Data::String(_) => parse_text_date_to_iso(&typed),
            _ => None,
        };
        Self { typed, iso }
    }
}

/// Dynamic column index mapping for monthly procedure sheets.
///
/// Supports two formats detected from the header row (ligne 2):
/// - New: CODE | NOM DOCTOLIB | NOM SECU | CAISSE | ADRESSE | TARIF | DATE | ENVOI | T | REMBSE | Versé | En attente | ...
/// - Old: CODE | NOM           |           CAISSE | ADRESSE | TARIF | DATE | ENVOI | T | REMBSE | Versé | En attente | ...
pub(super) struct ColIdx {
    pub(super) patient: usize,
    pub(super) fund: usize,
    pub(super) amount: usize,
    pub(super) date: usize,
    pub(super) payment_method: usize,
    pub(super) confirmed_payment_date: usize,
    pub(super) paid_amount: usize,
    pub(super) awaited_amount: usize,
}

impl ColIdx {
    /// Detect column indices from a header row.
    /// Returns None if essential columns (CAISSE, TARIF, DATE) are not found.
    ///
    /// Both formats share the same offsets relative to CAISSE:
    ///   T = CAISSE+5, REMBSE = CAISSE+6, Versé = CAISSE+7, En attente = CAISSE+8
    pub(super) fn from_header_row(row: &[calamine::Data]) -> Option<Self> {
        use codec::monthly_header as h;

        let mut fund = None;
        let mut amount = None;
        let mut date = None;
        let mut payment_method = None;
        let mut confirmed_payment_date = None;
        let mut paid_amount = None;
        let mut awaited_amount = None;

        for (i, cell) in row.iter().enumerate() {
            let val = cell.to_string();
            let trimmed = val.trim();
            let upper = trimmed.to_uppercase();
            match upper.as_str() {
                s if s == h::FUND => fund = Some(i),
                s if s == h::AMOUNT => amount = Some(i),
                s if s == h::DATE => date = Some(i),
                s if s == h::PAYMENT_METHOD => payment_method = Some(i),
                s if s == h::CONFIRMED_PAYMENT_DATE => confirmed_payment_date = Some(i),
                _ => {}
            }
            // Case-sensitive matches for accented labels.
            match trimmed {
                s if s == h::PAID_AMOUNT => paid_amount = Some(i),
                s if s == h::AWAITED_AMOUNT => awaited_amount = Some(i),
                _ => {}
            }
        }

        let fund = fund?;
        let amount = amount?;
        let date = date?;

        // Default offsets relative to the fund column when optional labels
        // are absent from the header row. These are parser fallback logic
        // (heuristic), not document data mapping — they intentionally stay
        // inline rather than being promoted to the codec.
        Some(ColIdx {
            patient: h::PATIENT_COL,
            fund,
            amount,
            date,
            payment_method: payment_method.unwrap_or(fund + 5),
            confirmed_payment_date: confirmed_payment_date.unwrap_or(fund + 6),
            paid_amount: paid_amount.unwrap_or(fund + 7),
            awaited_amount: awaited_amount.unwrap_or(fund + 8),
        })
    }
}

/// The parse's patients and funds, by the keys a monthly row names them with.
pub(super) struct RowLookups<'a> {
    pub(super) patient_by_ssn: &'a HashMap<String, String>,
    pub(super) patient_by_name: &'a HashMap<String, String>,
    /// EXI-032 — the patients without an SSN, by lowercased name.
    pub(super) patient_without_ssn_by_name: &'a HashMap<String, String>,
    pub(super) funds: &'a [ExcelFund],
}

impl RowLookups<'_> {
    /// EXI-090 — the fund spelled as the row spells it, else the first that is the same.
    fn fund_of(&self, identifier: &str) -> Option<&ExcelFund> {
        let is_spelled_so = |fund: &&ExcelFund| fund.fund_identifier == identifier;
        let is_same = |fund: &&ExcelFund| is_same_identifier(&fund.fund_identifier, identifier);
        (self.funds.iter().find(is_spelled_so)).or_else(|| self.funds.iter().find(is_same))
    }
}

/// Check if a string is an Excel error value (e.g., #N/A, #DIV/0!, #REF!)
pub(super) fn is_excel_error(value: &str) -> bool {
    let trimmed = value.trim();
    trimmed.starts_with('#') && (trimmed.ends_with('!') || trimmed == "#N/A")
}

/// EXI-020A — an `#N/A` name is never reported; another Excel error is.
pub(super) fn is_n_a(value: &str) -> bool {
    value.trim() == "#N/A"
}

/// EXI-030 — the SSN a cell holds: its 13 ASCII digits once every space
/// inside it is removed, non-breaking ones included; `None` otherwise.
pub(super) fn valid_ssn(cell: &str) -> Option<String> {
    let digits: String = cell.chars().filter(|c| !c.is_whitespace()).collect();
    (digits.len() == 13 && digits.chars().all(|c| c.is_ascii_digit())).then_some(digits)
}

/// EXI-034 — the valid SSN a monthly row holds, with its patient's name; `None` for a
/// row that has not both.
pub(super) fn row_ssn(
    row: &[calamine::Data],
    idx: &ColIdx,
    sheet: &str,
    row_number: u32,
) -> Option<RowSsn> {
    let ssn = valid_ssn(&row.first()?.to_string())?;
    let name = row.get(idx.patient)?.to_string().trim().to_string();
    (!name.is_empty() && !is_excel_error(&name)).then(|| RowSsn {
        sheet: sheet.to_string(),
        row_number,
        name,
        ssn,
    })
}

/// EXI-031 — the `temp_id` of a row's patient: by its SSN, else by its name with its
/// code that is no SSN, else by its name.
///
/// `row_ssn` is trimmed, its inner spaces kept: the `(code: …)` key is the cell as
/// typed (EXI-030); `valid_ssn` removes every space itself.
fn patient_temp_id(row_ssn: &str, patient_name: &str, lookups: &RowLookups) -> Option<String> {
    let name = patient_name.to_lowercase();
    if let Some(ssn) = valid_ssn(row_ssn) {
        // EXI-032 — an SSN no patient holds falls back to the name, for a
        // patient without an SSN only: one of the same name holding
        // another SSN never takes it.
        return (lookups.patient_by_ssn.get(&ssn))
            .or_else(|| lookups.patient_without_ssn_by_name.get(&name))
            .cloned();
    }
    let has_code = !row_ssn.is_empty() && !is_excel_error(row_ssn);
    let coded = has_code.then(|| format!("{patient_name} (code: {row_ssn})").to_lowercase());
    coded
        .and_then(|key| lookups.patient_by_name.get(&key))
        .or_else(|| lookups.patient_by_name.get(&name))
        .cloned()
}

/// Reports a row the parse leaves out. The log has the reason's code only: its
/// payload may hold the patient's name.
fn skip_row(issues: &mut ParsingIssues, month: &str, row_number: u32, reason: SkipReason) {
    let reason_code = reason.code();
    match reason {
        SkipReason::MissingDate | SkipReason::UnrecognizedDateFormat { .. } => {
            tracing::warn!(target: BACKEND, month, row = row_number, reason_code, "Skipping row")
        }
        _ => {
            tracing::debug!(target: BACKEND, month, row = row_number, reason_code, "Skipping row")
        }
    }
    issues.skipped_rows.push(SkippedRow {
        sheet: month.to_string(),
        row_number,
        reason,
    });
}

/// EXI-020A — a row too short for its date column is reported, unless empty or
/// its name is `#N/A`.
fn skip_short_row(
    row: &[calamine::Data],
    idx: &ColIdx,
    month: &str,
    row_number: u32,
    issues: &mut ParsingIssues,
) {
    let n_a = row.get(idx.patient).is_some_and(|c| is_n_a(&c.to_string()));
    if !n_a && row.iter().any(|c| !c.to_string().trim().is_empty()) {
        let needed = (idx.date + 1) as u32;
        let reason = SkipReason::InsufficientColumns { needed };
        skip_row(issues, month, row_number, reason);
    }
}

/// EXI-020, EXI-040 — one monthly-sheet row: its procedure, or `None` with
/// the reason pushed to `parsing_issues` (an empty or `#N/A` row is dropped
/// silently, EXI-220).
pub(super) fn procedure_from_row(
    row: &[calamine::Data],
    idx: &ColIdx,
    canonical_month: &str,
    row_number: u32,
    lookups: &RowLookups,
    parsing_issues: &mut ParsingIssues,
) -> Option<ExcelProcedure> {
    if row.len() < idx.date + 1 {
        skip_short_row(row, idx, canonical_month, row_number, parsing_issues);
        return None;
    }

    let RowCells {
        patient_name,
        fund_identifier,
        amount_str,
        date,
        payment_method,
        confirmed_payment_date,
        paid_amount,
        awaited_amount,
    } = RowCells::read(row, idx);

    // EXI-220 — an empty row, or one whose patient is `#N/A`, is dropped unreported.
    if [patient_name.as_str(), amount_str.as_str(), &date.typed]
        .iter()
        .all(|s| s.trim().is_empty())
        || is_n_a(&patient_name)
    {
        return None;
    }

    // EXI-020 — a missing or unparseable date skips the row, reported.
    let Some(procedure_date) = date.iso else {
        let reason = if date.typed.is_empty() {
            SkipReason::MissingDate
        } else {
            SkipReason::UnrecognizedDateFormat { value: date.typed }
        };
        skip_row(parsing_issues, canonical_month, row_number, reason);
        return None;
    };

    // A confirmed payment date that cannot be read is kept verbatim, so that
    // the import's EXI-280 gate reports it.
    let DateCell { typed, iso } = confirmed_payment_date;
    let confirmed_payment_date = iso.or_else(|| (!typed.is_empty()).then_some(typed));

    let row_ssn = row.first().map(|c| c.to_string()).unwrap_or_default();
    let patient_temp_id = patient_temp_id(row_ssn.trim(), &patient_name, lookups);
    let fund_temp_id = lookups
        .fund_of(&fund_identifier)
        .map(|fund| fund.temp_id.clone());

    // Validate patient exists; EXI-020A — an empty or Excel-error name is missing.
    let name_missing = patient_name.is_empty() || is_excel_error(&patient_name);
    let (false, Some(patient_id)) = (name_missing, patient_temp_id) else {
        let reason = if name_missing {
            SkipReason::MissingPatientName
        } else {
            SkipReason::PatientNotFound {
                name: patient_name.clone(),
            }
        };
        skip_row(parsing_issues, canonical_month, row_number, reason);
        return None;
    };

    // Validate fund exists if provided
    if !fund_identifier.is_empty() && fund_temp_id.is_none() {
        skip_row(
            parsing_issues,
            canonical_month,
            row_number,
            SkipReason::FundNotFound {
                identifier: fund_identifier.clone(),
            },
        );
        return None;
    }

    let Some(amount) = thousandths(&amount_str).filter(|amount| *amount > 0) else {
        skip_row(
            parsing_issues,
            canonical_month,
            row_number,
            SkipReason::InvalidAmount {
                value: amount_str.clone(),
            },
        );
        return None;
    };

    tracing::trace!(
        target: BACKEND,
        month = canonical_month,
        row = row_number,
        "Successfully parsed procedure"
    );

    Some(ExcelProcedure {
        patient_temp_id: patient_id,
        fund_temp_id,
        procedure_type_tmp_id: String::new(), // Will be set after parsing
        amount,
        procedure_date,
        sheet_month: canonical_month.to_string(),
        payment_method,
        confirmed_payment_date,
        paid_amount,
        awaited_amount,
        source_row: row_number, // IFC-026 — 1-based row index in the source sheet
    })
}

#[cfg(test)]
#[path = "monthly_row_tests.rs"]
mod tests;
