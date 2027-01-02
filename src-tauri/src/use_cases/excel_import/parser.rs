use crate::shared::logger::{why_it_stopped, BACKEND};
use crate::use_cases::excel_import::error::ExcelImportError;
use crate::use_cases::excel_import::excel_codec as codec;
use crate::use_cases::excel_import::excel_codec::{
    ExcelFund, ExcelPatient, ExcelProcedure, ParsedExcelData, ParsingIssues, RowSsn, SkipReason,
    SkippedRow,
};
use crate::use_cases::excel_import::monthly_row::{
    is_excel_error, is_n_a, name_typed, procedure_from_row, row_ssn, skip_row, valid_ssn,
    RowLookups,
};
use crate::use_cases::excel_import::monthly_sheets::{month_sheet, MonthSheet};
use crate::use_cases::excel_import::one_line::one_line;
use crate::use_cases::excel_import::sheet_rows::numbered_rows;
use crate::use_cases::excel_import::workbook_file;
use calamine::{Reader, Xlsx};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::path::Path;
use uuid::Uuid;

/// Service for parsing Excel files
pub struct ExcelParserService;

impl ExcelParserService {
    /// EXI-030, EXI-080 — a patient's name and SSN as stored, and the key that
    /// deduplicates it: the SSN when valid; otherwise the lowercased name, which
    /// carries a code that is not an SSN as `"{name} (code: {ssn})"`.
    fn patient_identity(name: String, ssn: &str) -> (String, String, String) {
        if let Some(ssn) = valid_ssn(ssn) {
            return (name, ssn.clone(), ssn);
        }
        let ssn = one_line(ssn.trim());
        let name = if ssn.is_empty() || is_excel_error(&ssn) {
            name
        } else {
            format!("{name} (code: {ssn})")
        };
        let key = name.to_lowercase();
        (name, String::new(), key)
    }

    /// Parse an Excel file and extract patients, funds, and procedures.
    ///
    /// Per-row issues and absent monthly sheets are collected into `ParsingIssues`.
    /// An error is a workbook that cannot be opened (`InvalidFormat`), one of its
    /// sheets too large or unreadable (`SheetTooLarge`, `SheetUnreadable`), or a
    /// reading that crashed (`ParseError`). `file_path` is the canonical path the
    /// command layer validated.
    ///
    /// Up to 1 GB is decompressed: the reading runs off the async runtime.
    pub async fn parse_excel(file_path: &Path) -> Result<ParsedExcelData, ExcelImportError> {
        let path = file_path.to_path_buf();
        tokio::task::spawn_blocking(move || Self::read_workbook(&path))
            .await
            .unwrap_or_else(|joined| {
                tracing::error!(target: BACKEND, reason = why_it_stopped(&joined), "The reading of the workbook did not end");
                Err(ExcelImportError::ParseError)
            })
    }

    fn read_workbook(file_path: &Path) -> Result<ParsedExcelData, ExcelImportError> {
        tracing::debug!(target: BACKEND, "Starting Excel file parse");

        let mut workbook = workbook_file::open(file_path)?;

        tracing::debug!(target: BACKEND, "Excel file opened successfully");

        let mut parsing_issues = ParsingIssues {
            skipped_rows: Vec::new(),
            missing_sheets: Vec::new(),
            unread_sheets: Vec::new(),
        };

        // Parse Patiente sheet (generates temp_ids)
        let patients = Self::parse_patients_sheet(&mut workbook, &mut parsing_issues);
        tracing::debug!(target: BACKEND, "Parsed {} patients from Patiente sheet", patients.len());

        // Fallback: if Patiente sheet was absent, extract patients from monthly sheets
        let patients_listed = !patients.is_empty();
        let patients = if patients.is_empty() {
            tracing::debug!(target: BACKEND, "Patiente sheet absent — extracting patients from monthly sheets");
            Self::extract_patients_from_monthly_sheets(&mut workbook)
        } else {
            patients
        };

        // Parse Secu sheet (generates temp_ids)
        let funds = Self::parse_funds_sheet(&mut workbook, &mut parsing_issues);
        tracing::debug!(target: BACKEND, "Parsed {} funds", funds.len());

        // Create lookup maps for procedures to reference patient/fund temp_ids
        // SSN-based lookup is primary (stable, avoids name variation issues)
        // Name-based lookup is fallback for patients without a valid SSN
        let patient_ssn_to_temp_id: HashMap<String, String> = patients
            .iter()
            .filter(|p| !p.ssn.is_empty())
            .map(|p| (p.ssn.clone(), p.temp_id.clone()))
            .collect();
        let patient_name_to_temp_id: HashMap<String, String> = patients
            .iter()
            .map(|p| (p.name.to_lowercase(), p.temp_id.clone()))
            .collect();
        let patient_without_ssn_name_to_temp_id: HashMap<String, String> = patients
            .iter()
            .filter(|p| p.ssn.is_empty())
            .map(|p| (p.name.to_lowercase(), p.temp_id.clone()))
            .collect();

        // Parse monthly sheets (uses temp_ids from patients/funds)
        let mut row_ssns = Vec::new();
        let mut procedures = Self::parse_procedures_sheets(
            &mut workbook,
            &mut parsing_issues,
            &mut row_ssns,
            &patient_ssn_to_temp_id,
            &patient_name_to_temp_id,
            &patient_without_ssn_name_to_temp_id,
            &funds,
        );
        tracing::debug!(target: BACKEND, "Parsed {} procedures", procedures.len());

        // Create tmp_ids for each unique procedure amount and assign to procedures
        let mut amount_to_procedure_type_tmp_id: HashMap<i64, String> = HashMap::new();
        for procedure in &procedures {
            amount_to_procedure_type_tmp_id
                .entry(procedure.amount)
                .or_insert_with(|| Uuid::new_v4().to_string());
        }

        // Update each procedure with its procedure_type_tmp_id
        for procedure in &mut procedures {
            if let Some(tmp_id) = amount_to_procedure_type_tmp_id.get(&procedure.amount) {
                procedure.procedure_type_tmp_id = tmp_id.clone();
            }
        }

        let result = ParsedExcelData {
            patients,
            patients_listed,
            row_ssns,
            funds,
            procedures,
            parsing_issues,
        };

        tracing::debug!(
            target: BACKEND,
            patients = result.patients.len(),
            funds = result.funds.len(),
            procedures = result.procedures.len(),
            "Excel parsing complete"
        );

        Ok(result)
    }

    /// Fallback: extract unique patients directly from monthly sheets.
    ///
    /// Used when the "Patiente" sheet is absent (old format).
    /// Deduplicates by SSN (col A = CODE). Patients without SSN are deduplicated by name.
    fn extract_patients_from_monthly_sheets(workbook: &mut Xlsx<File>) -> Vec<ExcelPatient> {
        let mut by_ssn: HashMap<String, ExcelPatient> = HashMap::new();
        let mut by_name: HashMap<String, ExcelPatient> = HashMap::new();

        for &(month, names) in codec::MONTHLY_SHEET_VARIATIONS {
            // EXI-035 — the rows of a sheet not read give no patient.
            let MonthSheet::Read(sheet) = month_sheet(workbook, month, names) else {
                continue;
            };
            for (_, row) in sheet.rows() {
                let ssn = row.first().map(|c| c.to_string()).unwrap_or_default();
                let ssn = ssn.trim().to_string();
                let name = row
                    .get(sheet.columns.patient)
                    .map(|c| c.to_string())
                    .unwrap_or_default();
                let name = one_line(name.trim());

                if name.is_empty() || is_excel_error(&name) {
                    continue;
                }

                let (name, ssn, key) = Self::patient_identity(name, &ssn);
                let by_key = if ssn.is_empty() {
                    &mut by_name
                } else {
                    &mut by_ssn
                };
                by_key.entry(key).or_insert_with(|| ExcelPatient {
                    temp_id: Uuid::new_v4().to_string(),
                    name,
                    ssn,
                    latest_fund: None,
                });
            }
        }

        let mut patients: Vec<ExcelPatient> = by_ssn.into_values().collect();
        patients.extend(by_name.into_values());
        tracing::debug!(
            target: BACKEND,
            "Extracted {} unique patients from monthly sheets",
            patients.len()
        );
        patients
    }

    /// Parse patients from Patiente sheet
    fn parse_patients_sheet(
        workbook: &mut Xlsx<File>,
        parsing_issues: &mut ParsingIssues,
    ) -> Vec<ExcelPatient> {
        let sheet_name = codec::PATIENTE_SHEET;

        let range = match workbook.worksheet_range(sheet_name) {
            Ok(r) => r,
            Err(_) => {
                tracing::debug!(target: BACKEND, sheet = sheet_name, "Sheet not found, skipping");
                // EXI-220 — "missing sheets" lists monthly sheets only.
                return Vec::new();
            }
        };

        Self::patients_from_rows(numbered_rows(&range), parsing_issues)
    }

    /// The patients of the Patiente sheet's rows, in order.
    fn patients_from_rows<'a>(
        rows: impl Iterator<Item = (u32, Cow<'a, [calamine::Data]>)>,
        parsing_issues: &mut ParsingIssues,
    ) -> Vec<ExcelPatient> {
        let sheet_name = codec::PATIENTE_SHEET;
        let mut patients = Vec::new();
        let mut seen = HashSet::new();
        for (row_number, row) in rows {
            if row.len() < 4 {
                tracing::warn!(
                    target: BACKEND,
                    row = row_number,
                    "Patiente row has less than 4 columns, skipping"
                );
                parsing_issues.skipped_rows.push(SkippedRow {
                    sheet: sheet_name.to_string(),
                    row_number,
                    patient_name: name_typed(row.first()),
                    reason: SkipReason::InsufficientColumns { needed: 4 },
                });
                continue;
            }

            let name = row.first().map(|c| c.to_string()).unwrap_or_default();
            let ssn = row.get(2).map(|c| c.to_string()).unwrap_or_default();
            let latest_fund_str = row.get(3).map(|c| c.to_string()).unwrap_or_default();

            // EXI-020B — an Excel-error name is reported as missing, except
            // `#N/A`, dropped silently; an SSN that is one reads as missing (EXI-030B).
            if is_excel_error(&name) {
                if !is_n_a(&name) {
                    parsing_issues.skipped_rows.push(SkippedRow {
                        sheet: sheet_name.to_string(),
                        row_number,
                        patient_name: None,
                        reason: SkipReason::MissingPatientName,
                    });
                }
                continue;
            }

            // Treat NO_FUND_PLACEHOLDER or empty as no fund.
            let latest_fund = match latest_fund_str.trim() {
                s if s.is_empty() || s == codec::NO_FUND_PLACEHOLDER => None,
                fund => Some(fund.to_string()),
            };

            // Only require name, SSN and fund are optional
            let name = one_line(name.trim());
            if !name.is_empty() {
                // EXI-030, EXI-080 — the SSN kept only when valid; a repeated
                // patient is the first row's.
                let (name, ssn, key) = Self::patient_identity(name, &ssn);
                if seen.insert(key) {
                    patients.push(ExcelPatient {
                        temp_id: Uuid::new_v4().to_string(),
                        name,
                        ssn,
                        latest_fund,
                    });
                }
            } else {
                tracing::warn!(target: BACKEND, row = row_number, "Skipping invalid patient row");
                parsing_issues.skipped_rows.push(SkippedRow {
                    sheet: sheet_name.to_string(),
                    row_number,
                    patient_name: None,
                    reason: SkipReason::MissingPatientName,
                });
            }
        }

        patients
    }

    /// Parse funds from Secu sheet
    fn parse_funds_sheet(
        workbook: &mut Xlsx<File>,
        parsing_issues: &mut ParsingIssues,
    ) -> Vec<ExcelFund> {
        let sheet_name = codec::SECU_SHEET;

        let range = match workbook.worksheet_range(sheet_name) {
            Ok(r) => r,
            Err(_) => {
                tracing::debug!(target: BACKEND, sheet = sheet_name, "Sheet not found, skipping");
                // EXI-220 — "missing sheets" lists monthly sheets only.
                return Vec::new();
            }
        };

        Self::funds_from_rows(numbered_rows(&range), parsing_issues)
    }

    /// The funds of the Secu sheet's rows, in order.
    fn funds_from_rows<'a>(
        rows: impl Iterator<Item = (u32, Cow<'a, [calamine::Data]>)>,
        parsing_issues: &mut ParsingIssues,
    ) -> Vec<ExcelFund> {
        let sheet_name = codec::SECU_SHEET;
        let mut funds = Vec::new();
        let mut seen = HashSet::new();
        for (row_number, row) in rows {
            if row.len() < 2 {
                tracing::warn!(
                    target: BACKEND,
                    row = row_number,
                    "Secu row has less than 2 columns, skipping"
                );
                parsing_issues.skipped_rows.push(SkippedRow {
                    sheet: sheet_name.to_string(),
                    row_number,
                    patient_name: None,
                    reason: SkipReason::InsufficientColumns { needed: 2 },
                });
                continue;
            }

            let fund_identifier = row.first().map(|c| c.to_string()).unwrap_or_default();
            let fund_name = (row.get(1)).map_or_else(String::new, |c| one_line(&c.to_string()));
            let fund_address_str = row.get(2).map(|c| c.to_string()).unwrap_or_default();

            // EXI-040A — never reported, whatever the other cell holds.
            if is_n_a(&fund_identifier) || is_n_a(&fund_name) {
                continue;
            }

            let fund_address = if !fund_address_str.trim().is_empty() {
                Some(fund_address_str)
            } else {
                None
            };

            // EXI-040 — a blank cell or an Excel error is a reported skip, not a fund
            // the import then refuses.
            let is_missing = |cell: &str| cell.trim().is_empty() || is_excel_error(cell);
            if !is_missing(&fund_identifier) && !is_missing(&fund_name) {
                // EXI-090 — a very same identifier is the first row's fund; another
                // spelling is resolved when the import runs.
                if !seen.insert(fund_identifier.clone()) {
                    continue;
                }
                funds.push(ExcelFund {
                    temp_id: Uuid::new_v4().to_string(),
                    fund_identifier,
                    fund_name,
                    fund_address,
                });
            } else {
                tracing::warn!(target: BACKEND, row = row_number, "Skipping invalid fund row");
                parsing_issues.skipped_rows.push(SkippedRow {
                    sheet: sheet_name.to_string(),
                    row_number,
                    patient_name: None,
                    reason: if is_missing(&fund_identifier) {
                        SkipReason::MissingFundIdentifier
                    } else {
                        SkipReason::MissingFundName
                    },
                });
            }
        }

        funds
    }

    /// Parse procedures from monthly sheets (Jan-Déc)
    fn parse_procedures_sheets(
        workbook: &mut Xlsx<File>,
        parsing_issues: &mut ParsingIssues,
        row_ssns: &mut Vec<RowSsn>,
        patient_ssn_to_temp_id: &HashMap<String, String>,
        patient_name_to_temp_id: &HashMap<String, String>,
        patient_without_ssn_name_to_temp_id: &HashMap<String, String>,
        funds: &[ExcelFund],
    ) -> Vec<ExcelProcedure> {
        let mut procedures = Vec::new();
        let lookups = RowLookups {
            patient_by_ssn: patient_ssn_to_temp_id,
            patient_by_name: patient_name_to_temp_id,
            patient_without_ssn_by_name: patient_without_ssn_name_to_temp_id,
            funds,
        };

        for &(month, names) in codec::MONTHLY_SHEET_VARIATIONS {
            let sheet = match month_sheet(workbook, month, names) {
                MonthSheet::Missing => {
                    tracing::debug!(target: BACKEND, month, "Month sheet not found");
                    parsing_issues.missing_sheets.push(month.to_string());
                    continue;
                }
                MonthSheet::Empty => continue,
                MonthSheet::NotRead {
                    sheet,
                    row_ssns: ssns,
                } => {
                    tracing::warn!(target: BACKEND, month, reason_code = sheet.reason.code(), "Monthly sheet not read");
                    parsing_issues.unread_sheets.push(sheet);
                    row_ssns.extend(ssns);
                    continue;
                }
                MonthSheet::Read(sheet) => sheet,
            };
            let columns = &sheet.columns;
            tracing::debug!(
                target: BACKEND,
                month,
                header_row = sheet.header_number(),
                fund_col = columns.fund,
                amount_col = columns.amount,
                "Processing month sheet"
            );
            for title in columns.titles_not_read() {
                let title = title.to_string();
                let reason = SkipReason::ColumnNotRead { title };
                skip_row(parsing_issues, month, sheet.header_number(), None, reason);
            }
            for (row_number, row) in sheet.rows() {
                row_ssns.extend(row_ssn(&row, month, row_number));
                procedures.extend(procedure_from_row(
                    &row,
                    columns,
                    month,
                    row_number,
                    &lookups,
                    parsing_issues,
                ));
            }
        }

        procedures
    }
}

#[cfg(test)]
#[path = "parser_tests.rs"]
mod tests;
