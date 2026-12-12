use crate::shared::logger::BACKEND;
use crate::use_cases::excel_import::error::ExcelImportError;
use crate::use_cases::excel_import::excel_codec as codec;
use crate::use_cases::excel_import::excel_codec::{
    convert_excel_date_to_iso, parse_text_date_to_iso, ExcelFund, ExcelPatient, ExcelProcedure,
    ParsedExcelData, ParsingIssues, SkipReason, SkippedRow,
};
use calamine::{Reader, Xlsx};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::path::Path;
use uuid::Uuid;

/// The largest workbook read: a picked file above it is refused before it is
/// opened (#512).
const MAX_XLSX_BYTES: u64 = 50 * 1024 * 1024;

/// The parse's patients and funds, by the keys a monthly row names them with.
struct RowLookups<'a> {
    patient_by_ssn: &'a HashMap<String, String>,
    patient_by_name: &'a HashMap<String, String>,
    /// EXI-032 — the patients without an SSN, by lowercased name.
    patient_without_ssn_by_name: &'a HashMap<String, String>,
    fund_by_identifier: &'a HashMap<String, String>,
}

/// A date cell in ISO: an Excel serial number first, then a text date.
fn iso_date(cell: &str) -> Option<String> {
    cell.parse::<f64>()
        .ok()
        .and_then(convert_excel_date_to_iso)
        .or_else(|| parse_text_date_to_iso(cell))
}

/// The cells of a monthly-sheet row the parse reads, as typed unless said.
struct RowCells {
    /// Trimmed (EXI-080).
    patient_name: String,
    /// Trimmed; empty for a patient without a fund.
    fund_identifier: String,
    amount_str: String,
    date_cell: String,
    payment_method: Option<String>,
    confirmed_payment_date_cell: String,
    paid_amount: Option<i64>,
    awaited_amount: Option<i64>,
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
        let date_cell = row.get(idx.date).map(|c| c.to_string()).unwrap_or_default();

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
        let confirmed_payment_date_cell = row
            .get(idx.confirmed_payment_date)
            .map(|c| c.to_string())
            .unwrap_or_default();
        let paid_amount = row
            .get(idx.paid_amount)
            .map(|c| c.to_string())
            .and_then(|s| s.trim().parse::<f64>().ok())
            .map(|v| (v * 1000.0).round() as i64);
        let awaited_amount = row
            .get(idx.awaited_amount)
            .map(|c| c.to_string())
            .and_then(|s| s.trim().parse::<f64>().ok())
            .map(|v| (v * 1000.0).round() as i64);

        Self {
            patient_name,
            fund_identifier,
            amount_str,
            date_cell,
            payment_method,
            confirmed_payment_date_cell,
            paid_amount,
            awaited_amount,
        }
    }
}

/// Dynamic column index mapping for monthly procedure sheets.
///
/// Supports two formats detected from the header row (ligne 2):
/// - New: CODE | NOM DOCTOLIB | NOM SECU | CAISSE | ADRESSE | TARIF | DATE | ENVOI | T | REMBSE | Versé | En attente | ...
/// - Old: CODE | NOM           |           CAISSE | ADRESSE | TARIF | DATE | ENVOI | T | REMBSE | Versé | En attente | ...
struct ColIdx {
    patient: usize,
    fund: usize,
    amount: usize,
    date: usize,
    payment_method: usize,
    confirmed_payment_date: usize,
    paid_amount: usize,
    awaited_amount: usize,
}

impl ColIdx {
    /// Detect column indices from a header row.
    /// Returns None if essential columns (CAISSE, TARIF, DATE) are not found.
    ///
    /// Both formats share the same offsets relative to CAISSE:
    ///   T = CAISSE+5, REMBSE = CAISSE+6, Versé = CAISSE+7, En attente = CAISSE+8
    fn from_header_row(row: &[calamine::Data]) -> Option<Self> {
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

/// Service for parsing Excel files
pub struct ExcelParserService;

impl ExcelParserService {
    /// Check if a string is an Excel error value (e.g., #N/A, #DIV/0!, #REF!)
    fn is_excel_error(value: &str) -> bool {
        let trimmed = value.trim();
        trimmed.starts_with('#') && (trimmed.ends_with('!') || trimmed == "#N/A")
    }

    /// EXI-020A — an `#N/A` name is never reported; another Excel error is.
    fn is_n_a(value: &str) -> bool {
        value.trim() == "#N/A"
    }

    /// EXI-030 — the SSN a cell holds: its 13 ASCII digits once every space
    /// inside it is removed, non-breaking ones included; `None` otherwise.
    fn valid_ssn(cell: &str) -> Option<String> {
        let digits: String = cell.chars().filter(|c| !c.is_whitespace()).collect();
        (digits.len() == 13 && digits.chars().all(|c| c.is_ascii_digit())).then_some(digits)
    }

    /// EXI-030, EXI-080 — a patient's name and SSN as stored, and the key that
    /// deduplicates it: the SSN when valid; otherwise the lowercased name, which
    /// carries a code that is not an SSN as `"{name} (code: {ssn})"`.
    fn patient_identity(name: String, ssn: &str) -> (String, String, String) {
        if let Some(ssn) = Self::valid_ssn(ssn) {
            return (name, ssn.clone(), ssn);
        }
        let ssn = ssn.trim();
        let name = if ssn.is_empty() || Self::is_excel_error(ssn) {
            name
        } else {
            format!("{name} (code: {ssn})")
        };
        let key = name.to_lowercase();
        (name, String::new(), key)
    }

    /// Refuses a file above `cap` bytes before calamine reads it (#512).
    fn ensure_under_cap(file: &File, cap: u64) -> Result<(), ExcelImportError> {
        let size = file.metadata().map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "Failed to read the Excel file's size");
            ExcelImportError::InvalidFormat
        })?;
        if size.len() > cap {
            tracing::error!(target: BACKEND, cap, "Excel file above its size cap");
            return Err(ExcelImportError::InvalidFormat);
        }
        Ok(())
    }

    /// Parse an Excel file and extract patients, funds, and procedures.
    ///
    /// Per-row issues are collected into `ParsingIssues`; only structural
    /// failures (unopenable file, unreadable workbook, sheet parse failure)
    /// are returned as a typed [`ExcelImportError`]. `file_path` is the
    /// canonical path the command layer validated.
    pub async fn parse_excel(file_path: &Path) -> Result<ParsedExcelData, ExcelImportError> {
        tracing::debug!(target: BACKEND, "Starting Excel file parse");

        let file = File::open(file_path).map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "Failed to open Excel file");
            ExcelImportError::InvalidFormat
        })?;
        Self::ensure_under_cap(&file, MAX_XLSX_BYTES)?;
        let mut workbook = Xlsx::new(file).map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "Failed to read file as xlsx workbook");
            ExcelImportError::InvalidFormat
        })?;

        tracing::debug!(target: BACKEND, "Excel file opened successfully");

        let mut parsing_issues = ParsingIssues {
            skipped_rows: Vec::new(),
            missing_sheets: Vec::new(),
        };

        // Parse Patiente sheet (generates temp_ids)
        let patients =
            Self::parse_patients_sheet(&mut workbook, &mut parsing_issues).map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "Failed to parse Patiente sheet");
                ExcelImportError::ParseError
            })?;
        tracing::debug!(target: BACKEND, "Parsed {} patients from Patiente sheet", patients.len());

        // Fallback: if Patiente sheet was absent, extract patients from monthly sheets
        let patients = if patients.is_empty() {
            tracing::debug!(target: BACKEND, "Patiente sheet absent — extracting patients from monthly sheets");
            Self::extract_patients_from_monthly_sheets(&mut workbook).map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "Failed to extract patients from monthly sheets");
                ExcelImportError::ParseError
            })?
        } else {
            patients
        };

        // Parse Secu sheet (generates temp_ids)
        let funds = Self::parse_funds_sheet(&mut workbook, &mut parsing_issues).map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "Failed to parse Secu sheet");
            ExcelImportError::ParseError
        })?;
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
        let fund_identifier_to_temp_id: HashMap<String, String> = funds
            .iter()
            .map(|f| (f.fund_identifier.clone(), f.temp_id.clone()))
            .collect();

        // Parse monthly sheets (uses temp_ids from patients/funds)
        let mut procedures = Self::parse_procedures_sheets(
            &mut workbook,
            &mut parsing_issues,
            &patient_ssn_to_temp_id,
            &patient_name_to_temp_id,
            &patient_without_ssn_name_to_temp_id,
            &fund_identifier_to_temp_id,
        )
        .map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "Failed to parse monthly procedure sheets");
            ExcelImportError::ParseError
        })?;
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
    fn extract_patients_from_monthly_sheets(
        workbook: &mut Xlsx<File>,
    ) -> anyhow::Result<Vec<ExcelPatient>> {
        let mut by_ssn: HashMap<String, ExcelPatient> = HashMap::new();
        let mut by_name: HashMap<String, ExcelPatient> = HashMap::new();

        for &(_, variations) in codec::MONTHLY_SHEET_VARIATIONS {
            for &variation in variations {
                if let Ok(range) = workbook.worksheet_range(variation) {
                    let mut col_idx: Option<ColIdx> = None;
                    for row in range.rows() {
                        if col_idx.is_none() {
                            if let Some(detected) = ColIdx::from_header_row(row) {
                                col_idx = Some(detected);
                            }
                            continue;
                        }
                        let Some(idx) = col_idx.as_ref() else {
                            continue;
                        };

                        let ssn = row.first().map(|c| c.to_string()).unwrap_or_default();
                        let ssn = ssn.trim().to_string();
                        let name = row
                            .get(idx.patient)
                            .map(|c| c.to_string())
                            .unwrap_or_default();
                        let name = name.trim().to_string();

                        if name.is_empty() || Self::is_excel_error(&name) {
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
                    break; // found this month variation, stop trying others
                }
            }
        }

        let mut patients: Vec<ExcelPatient> = by_ssn.into_values().collect();
        patients.extend(by_name.into_values());
        tracing::debug!(
            target: BACKEND,
            "Extracted {} unique patients from monthly sheets",
            patients.len()
        );
        Ok(patients)
    }

    /// Parse patients from Patiente sheet
    fn parse_patients_sheet(
        workbook: &mut Xlsx<File>,
        parsing_issues: &mut ParsingIssues,
    ) -> anyhow::Result<Vec<ExcelPatient>> {
        let sheet_name = codec::PATIENTE_SHEET;

        let range = match workbook.worksheet_range(sheet_name) {
            Ok(r) => r,
            Err(_) => {
                tracing::debug!(target: BACKEND, sheet = sheet_name, "Sheet not found, skipping");
                // EXI-220 — "missing sheets" lists monthly sheets only.
                return Ok(Vec::new());
            }
        };

        Ok(Self::patients_from_rows(range.rows(), parsing_issues))
    }

    /// The patients of the Patiente sheet's rows, in order.
    fn patients_from_rows<'a>(
        rows: impl Iterator<Item = &'a [calamine::Data]>,
        parsing_issues: &mut ParsingIssues,
    ) -> Vec<ExcelPatient> {
        let sheet_name = codec::PATIENTE_SHEET;
        let mut patients = Vec::new();
        let mut seen = HashSet::new();
        for (row_idx, row) in rows.enumerate() {
            let row_number = (row_idx + 1) as u32;

            if row.len() < 4 {
                tracing::warn!(
                    target: BACKEND,
                    row = row_number,
                    "Patiente row has less than 4 columns, skipping"
                );
                parsing_issues.skipped_rows.push(SkippedRow {
                    sheet: sheet_name.to_string(),
                    row_number,
                    reason: SkipReason::InsufficientColumns { needed: 4 },
                });
                continue;
            }

            let name = row.first().map(|c| c.to_string()).unwrap_or_default();
            let ssn = row.get(2).map(|c| c.to_string()).unwrap_or_default();
            let latest_fund_str = row.get(3).map(|c| c.to_string()).unwrap_or_default();

            // EXI-020B — an Excel-error name is reported as missing, except
            // `#N/A`, dropped silently; an SSN that is one reads as missing (EXI-030B).
            if Self::is_excel_error(&name) {
                if !Self::is_n_a(&name) {
                    parsing_issues.skipped_rows.push(SkippedRow {
                        sheet: sheet_name.to_string(),
                        row_number,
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
            let name = name.trim().to_string();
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
    ) -> anyhow::Result<Vec<ExcelFund>> {
        let sheet_name = codec::SECU_SHEET;

        let range = match workbook.worksheet_range(sheet_name) {
            Ok(r) => r,
            Err(_) => {
                tracing::debug!(target: BACKEND, sheet = sheet_name, "Sheet not found, skipping");
                // EXI-220 — "missing sheets" lists monthly sheets only.
                return Ok(Vec::new());
            }
        };

        Ok(Self::funds_from_rows(range.rows(), parsing_issues))
    }

    /// The funds of the Secu sheet's rows, in order.
    fn funds_from_rows<'a>(
        rows: impl Iterator<Item = &'a [calamine::Data]>,
        parsing_issues: &mut ParsingIssues,
    ) -> Vec<ExcelFund> {
        let sheet_name = codec::SECU_SHEET;
        let mut funds = Vec::new();
        let mut seen = HashSet::new();
        for (row_idx, row) in rows.enumerate() {
            let row_number = (row_idx + 1) as u32;

            if row.len() < 2 {
                tracing::warn!(
                    target: BACKEND,
                    row = row_number,
                    "Secu row has less than 2 columns, skipping"
                );
                parsing_issues.skipped_rows.push(SkippedRow {
                    sheet: sheet_name.to_string(),
                    row_number,
                    reason: SkipReason::InsufficientColumns { needed: 2 },
                });
                continue;
            }

            let fund_identifier = row.first().map(|c| c.to_string()).unwrap_or_default();
            let fund_name = row.get(1).map(|c| c.to_string()).unwrap_or_default();
            let fund_address_str = row.get(2).map(|c| c.to_string()).unwrap_or_default();

            // Skip rows with Excel error values silently
            if Self::is_excel_error(&fund_identifier) || Self::is_excel_error(&fund_name) {
                continue;
            }

            let fund_address = if !fund_address_str.trim().is_empty() {
                Some(fund_address_str)
            } else {
                None
            };

            // EXI-040 — a blank cell is a reported skip, not a fund the import
            // then refuses.
            if !fund_identifier.trim().is_empty() && !fund_name.trim().is_empty() {
                // EXI-090 — a repeated identifier is the first row's fund.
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
                    reason: if fund_identifier.trim().is_empty() {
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
        patient_ssn_to_temp_id: &HashMap<String, String>,
        patient_name_to_temp_id: &HashMap<String, String>,
        patient_without_ssn_name_to_temp_id: &HashMap<String, String>,
        fund_identifier_to_temp_id: &HashMap<String, String>,
    ) -> anyhow::Result<Vec<ExcelProcedure>> {
        let mut procedures = Vec::new();
        let lookups = RowLookups {
            patient_by_ssn: patient_ssn_to_temp_id,
            patient_by_name: patient_name_to_temp_id,
            patient_without_ssn_by_name: patient_without_ssn_name_to_temp_id,
            fund_by_identifier: fund_identifier_to_temp_id,
        };

        for &(canonical_month, variations) in codec::MONTHLY_SHEET_VARIATIONS {
            let mut found = false;
            for &variation in variations {
                if let Ok(range) = workbook.worksheet_range(variation) {
                    found = true;
                    tracing::debug!(
                        target: BACKEND,
                        month = canonical_month,
                        sheet = variation,
                        "Found month sheet"
                    );
                    let total_rows = range.rows().count();
                    tracing::debug!(
                        target: BACKEND,
                        month = canonical_month,
                        total_rows = total_rows,
                        "Processing month sheet"
                    );

                    let mut col_idx: Option<ColIdx> = None;
                    for (row_idx, row) in range.rows().enumerate() {
                        let row_number = (row_idx + 1) as u32;

                        // Detect header row by looking for "CAISSE", "TARIF", "DATE" labels
                        if col_idx.is_none() {
                            if let Some(detected) = ColIdx::from_header_row(row) {
                                tracing::debug!(
                                    target: BACKEND,
                                    month = canonical_month,
                                    row = row_number,
                                    fund_col = detected.fund,
                                    amount_col = detected.amount,
                                    "Detected column layout from header row"
                                );
                                col_idx = Some(detected);
                            }
                            continue;
                        }

                        let Some(idx) = col_idx.as_ref() else {
                            continue;
                        };

                        if let Some(procedure) = Self::procedure_from_row(
                            row,
                            idx,
                            canonical_month,
                            row_number,
                            &lookups,
                            parsing_issues,
                        ) {
                            procedures.push(procedure);
                        }
                    }
                    break; // Found the month, stop trying other variations
                }
            }

            // Only report as missing if none of the variations were found
            if !found {
                tracing::debug!(target: BACKEND, month = canonical_month, "Month sheet not found");
                parsing_issues
                    .missing_sheets
                    .push(canonical_month.to_string());
            }
        }

        Ok(procedures)
    }

    /// Look up patient temp_id:
    /// 1. By SSN (col 0) — primary, avoids name variation issues
    /// 2. By name (case-insensitive) — fallback for patients without valid SSN
    /// 3. By name + "(code: SSN)" — fallback for invalid-SSN patients
    ///
    /// `row_ssn` is trimmed, its inner spaces kept: the `(code: …)` key is the cell as
    /// typed (EXI-030); `valid_ssn` removes every space itself.
    fn patient_temp_id(row_ssn: &str, patient_name: &str, lookups: &RowLookups) -> Option<String> {
        if let Some(ssn) = Self::valid_ssn(row_ssn) {
            // EXI-032 — an SSN no patient holds falls back to the name, for a
            // patient without an SSN only: one of the same name holding
            // another SSN never takes it.
            lookups.patient_by_ssn.get(&ssn).cloned().or_else(|| {
                lookups
                    .patient_without_ssn_by_name
                    .get(&patient_name.to_lowercase())
                    .cloned()
            })
        } else {
            lookups
                .patient_by_name
                .get(&patient_name.to_lowercase())
                .cloned()
                .or_else(|| {
                    // Patient stored with "(code: SSN)" suffix (invalid SSN).
                    if !row_ssn.is_empty() && !Self::is_excel_error(row_ssn) {
                        let key = format!("{patient_name} (code: {row_ssn})").to_lowercase();
                        lookups.patient_by_name.get(&key).cloned()
                    } else {
                        None
                    }
                })
        }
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
        let n_a = row
            .get(idx.patient)
            .is_some_and(|c| Self::is_n_a(&c.to_string()));
        if !n_a && row.iter().any(|c| !c.to_string().trim().is_empty()) {
            let needed = (idx.date + 1) as u32;
            let reason = SkipReason::InsufficientColumns { needed };
            Self::skip_row(issues, month, row_number, reason);
        }
    }

    /// EXI-020, EXI-040 — one monthly-sheet row: its procedure, or `None` with
    /// the reason pushed to `parsing_issues` (an empty or `#N/A` row is dropped
    /// silently, EXI-220).
    fn procedure_from_row(
        row: &[calamine::Data],
        idx: &ColIdx,
        canonical_month: &str,
        row_number: u32,
        lookups: &RowLookups,
        parsing_issues: &mut ParsingIssues,
    ) -> Option<ExcelProcedure> {
        if row.len() < idx.date + 1 {
            Self::skip_short_row(row, idx, canonical_month, row_number, parsing_issues);
            return None;
        }

        let RowCells {
            patient_name,
            fund_identifier,
            amount_str,
            date_cell,
            payment_method,
            confirmed_payment_date_cell,
            paid_amount,
            awaited_amount,
        } = RowCells::read(row, idx);

        // EXI-220 — an empty row, or one whose patient is `#N/A`, is dropped unreported.
        let trimmed_date = date_cell.trim();
        if [patient_name.as_str(), amount_str.as_str(), trimmed_date]
            .iter()
            .all(|s| s.trim().is_empty())
            || Self::is_n_a(&patient_name)
        {
            return None;
        }

        let procedure_date = iso_date(trimmed_date);

        // EXI-020 — a missing or unparseable date skips the row, reported.
        let Some(procedure_date) = procedure_date else {
            let reason = if trimmed_date.is_empty() {
                SkipReason::MissingDate
            } else {
                SkipReason::UnrecognizedDateFormat {
                    value: trimmed_date.to_string(),
                }
            };
            Self::skip_row(parsing_issues, canonical_month, row_number, reason);
            return None;
        };

        // A confirmed payment date that cannot be read is kept verbatim, so that
        // the import's EXI-280 gate reports it.
        let trimmed_cpd = confirmed_payment_date_cell.trim();
        let confirmed_payment_date = iso_date(trimmed_cpd)
            .or_else(|| (!trimmed_cpd.is_empty()).then(|| trimmed_cpd.to_string()));

        let row_ssn = row.first().map(|c| c.to_string()).unwrap_or_default();
        let patient_temp_id = Self::patient_temp_id(row_ssn.trim(), &patient_name, lookups);
        let fund_temp_id = lookups.fund_by_identifier.get(&fund_identifier).cloned();

        // Validate patient exists; EXI-020A — an empty or Excel-error name is missing.
        let name_missing = patient_name.is_empty() || Self::is_excel_error(&patient_name);
        let (false, Some(patient_id)) = (name_missing, patient_temp_id) else {
            let reason = if name_missing {
                SkipReason::MissingPatientName
            } else {
                SkipReason::PatientNotFound {
                    name: patient_name.clone(),
                }
            };
            Self::skip_row(parsing_issues, canonical_month, row_number, reason);
            return None;
        };

        // Validate fund exists if provided
        if !fund_identifier.is_empty() && fund_temp_id.is_none() {
            Self::skip_row(
                parsing_issues,
                canonical_month,
                row_number,
                SkipReason::FundNotFound {
                    identifier: fund_identifier.clone(),
                },
            );
            return None;
        }

        let amount_euros: f64 = amount_str.parse().unwrap_or(0.0);
        let amount = (amount_euros * 1000.0).round() as i64;
        if amount <= 0 {
            Self::skip_row(
                parsing_issues,
                canonical_month,
                row_number,
                SkipReason::InvalidAmount {
                    value: amount_str.clone(),
                },
            );
            return None;
        }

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
}

#[cfg(test)]
#[path = "parser_tests.rs"]
mod tests;
