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
        // EXI-020A — a row too short for its date column is reported, unless
        // empty or its name is `#N/A`.
        if row.len() < idx.date + 1 {
            let n_a = row
                .get(idx.patient)
                .is_some_and(|c| Self::is_n_a(&c.to_string()));
            if !n_a && row.iter().any(|c| !c.to_string().trim().is_empty()) {
                parsing_issues.skipped_rows.push(SkippedRow {
                    sheet: canonical_month.to_string(),
                    row_number,
                    reason: SkipReason::InsufficientColumns {
                        needed: (idx.date + 1) as u32,
                    },
                });
            }
            return None;
        }

        // EXI-080 — the name key is the name trimmed at its ends, then lowercased.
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

        // EXI-220 — an empty row, or one whose patient is `#N/A`, is dropped unreported.
        let trimmed_date = date_cell.trim();
        if [patient_name.as_str(), amount_str.as_str(), trimmed_date]
            .iter()
            .all(|s| s.trim().is_empty())
            || Self::is_n_a(&patient_name)
        {
            return None;
        }

        // Convert date: try Excel serial number first, then text fallback
        let procedure_date = trimmed_date
            .parse::<f64>()
            .ok()
            .and_then(convert_excel_date_to_iso)
            .or_else(|| parse_text_date_to_iso(trimmed_date));

        // EXI-020 — a missing or unparseable date skips the row, reported.
        let Some(procedure_date) = procedure_date else {
            let reason = if trimmed_date.is_empty() {
                SkipReason::MissingDate
            } else {
                SkipReason::UnrecognizedDateFormat {
                    value: trimmed_date.to_string(),
                }
            };
            tracing::warn!(
                target: BACKEND,
                month = canonical_month,
                row = row_number,
                reason_code = reason.code(),
                "Skipping row: no usable date"
            );
            parsing_issues.skipped_rows.push(SkippedRow {
                sheet: canonical_month.to_string(),
                row_number,
                reason,
            });
            return None;
        };

        // Convert confirmed_payment_date: try Excel serial number first, then
        // text fallback; a cell that parses as neither is kept verbatim so the
        // import's EXI-280 gate reports it.
        let trimmed_cpd = confirmed_payment_date_cell.trim();
        let confirmed_payment_date = trimmed_cpd
            .parse::<f64>()
            .ok()
            .and_then(convert_excel_date_to_iso)
            .or_else(|| parse_text_date_to_iso(trimmed_cpd))
            .or_else(|| (!trimmed_cpd.is_empty()).then(|| trimmed_cpd.to_string()));

        // Look up patient temp_id:
        // 1. By SSN (col 0) — primary, avoids name variation issues
        // 2. By name (case-insensitive) — fallback for patients without valid SSN
        // 3. By name + "(code: SSN)" — fallback for invalid-SSN patients
        let row_ssn = row.first().map(|c| c.to_string()).unwrap_or_default();
        // Trimmed, inner spaces kept: the `(code: …)` key below is the cell as
        // typed (EXI-030); `valid_ssn` removes every space itself.
        let row_ssn = row_ssn.trim();
        let patient_temp_id = if let Some(ssn) = Self::valid_ssn(row_ssn) {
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
        };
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
            // Code only — the PatientNotFound payload carries
            // the patient name (PII) and must not reach logs.
            tracing::debug!(
                target: BACKEND,
                month = canonical_month,
                row = row_number,
                reason_code = reason.code(),
                "Skipping row"
            );
            parsing_issues.skipped_rows.push(SkippedRow {
                sheet: canonical_month.to_string(),
                row_number,
                reason,
            });
            return None;
        };

        // Validate fund exists if provided
        if !fund_identifier.is_empty() && fund_temp_id.is_none() {
            tracing::debug!(
                target: BACKEND,
                month = canonical_month,
                row = row_number,
                "Skipping row: fund not found in parsed funds"
            );
            parsing_issues.skipped_rows.push(SkippedRow {
                sheet: canonical_month.to_string(),
                row_number,
                reason: SkipReason::FundNotFound {
                    identifier: fund_identifier.clone(),
                },
            });
            return None;
        }

        let amount_euros: f64 = amount_str.parse().unwrap_or(0.0);
        let amount = (amount_euros * 1000.0).round() as i64;
        if amount <= 0 {
            tracing::debug!(
                target: BACKEND,
                month = canonical_month,
                row = row_number,
                "Skipping procedure with invalid amount"
            );
            parsing_issues.skipped_rows.push(SkippedRow {
                sheet: canonical_month.to_string(),
                row_number,
                reason: SkipReason::InvalidAmount {
                    value: amount_str.clone(),
                },
            });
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
mod tests {
    use super::*;

    fn s(v: &str) -> calamine::Data {
        calamine::Data::String(v.to_string())
    }

    // --- Patiente and Secu sheets (EXI-030, EXI-080, EXI-090; DEBT-035, DEBT-046) ---

    fn issues() -> ParsingIssues {
        ParsingIssues {
            skipped_rows: Vec::new(),
            missing_sheets: Vec::new(),
        }
    }

    fn patient_row(name: &str, ssn: &str) -> Vec<calamine::Data> {
        vec![s(name), s(""), s(ssn), s("")]
    }

    #[test]
    fn exi_030_a_patient_sheet_ssn_that_is_not_13_digits_goes_into_the_name() {
        let rows = [patient_row("Patient A", "12345")];

        let patients =
            ExcelParserService::patients_from_rows(rows.iter().map(Vec::as_slice), &mut issues());

        assert_eq!(patients.len(), 1);
        assert_eq!(patients[0].ssn, "");
        assert_eq!(patients[0].name, "Patient A (code: 12345)");
    }

    #[test]
    fn exi_030_a_valid_patient_sheet_ssn_is_kept() {
        let rows = [patient_row("Patient A", "1234567890123")];

        let patients =
            ExcelParserService::patients_from_rows(rows.iter().map(Vec::as_slice), &mut issues());

        assert_eq!(patients[0].ssn, "1234567890123");
        assert_eq!(patients[0].name, "Patient A");
    }

    #[test]
    fn exi_030_a_patient_sheet_ssn_typed_with_spaces_is_valid() {
        let rows = [
            patient_row("Patient A", "1 23 45 67 890 123"),
            patient_row("Patient B", "2\u{a0}23\u{202f}45 67\t890 123"),
        ];

        let patients =
            ExcelParserService::patients_from_rows(rows.iter().map(Vec::as_slice), &mut issues());

        let kept: Vec<(&str, &str)> = patients
            .iter()
            .map(|p| (p.name.as_str(), p.ssn.as_str()))
            .collect();
        assert_eq!(
            kept,
            vec![
                ("Patient A", "1234567890123"),
                ("Patient B", "2234567890123")
            ]
        );
    }

    #[test]
    fn exi_030_a_code_not_13_digits_once_its_spaces_removed_stays_a_code() {
        let rows = [patient_row("Patient A", "12 345")];

        let patients =
            ExcelParserService::patients_from_rows(rows.iter().map(Vec::as_slice), &mut issues());

        assert_eq!(
            (patients[0].name.as_str(), patients[0].ssn.as_str()),
            ("Patient A (code: 12 345)", "")
        );
    }

    #[test]
    fn exi_080_an_ssn_with_and_without_spaces_is_one_patient() {
        let rows = [
            patient_row("Patient A", "1 23 45 67 890 123"),
            patient_row("Patient A bis", "1234567890123"),
        ];

        let patients =
            ExcelParserService::patients_from_rows(rows.iter().map(Vec::as_slice), &mut issues());

        let names: Vec<&str> = patients.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, vec!["Patient A"]);
    }

    #[test]
    fn exi_080_two_patient_sheet_rows_with_the_same_key_are_one_patient() {
        let rows = [
            patient_row("Patient A", "1234567890123"),
            patient_row("Patient A bis", "1234567890123"),
            patient_row("Patient B", ""),
            patient_row("patient b", ""),
        ];

        let patients =
            ExcelParserService::patients_from_rows(rows.iter().map(Vec::as_slice), &mut issues());

        let names: Vec<&str> = patients.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, vec!["Patient A", "Patient B"]);
    }

    #[test]
    fn exi_030_a_patient_sheet_ssn_that_is_an_excel_error_reads_as_missing() {
        let rows = [patient_row("Patient A", "#N/A")];

        let patients =
            ExcelParserService::patients_from_rows(rows.iter().map(Vec::as_slice), &mut issues());

        assert_eq!(patients.len(), 1);
        assert_eq!(
            (patients[0].name.as_str(), patients[0].ssn.as_str()),
            ("Patient A", "")
        );
    }

    #[test]
    fn exi_040_a_blank_secu_cell_is_a_reported_skip() {
        let rows = [vec![s("  "), s("Fund 75")], vec![s("93"), s(" ")]];
        let mut issues = issues();

        let funds =
            ExcelParserService::funds_from_rows(rows.iter().map(Vec::as_slice), &mut issues);

        assert!(funds.is_empty());
        let reasons: Vec<_> = issues
            .skipped_rows
            .iter()
            .map(|r| r.reason.clone())
            .collect();
        assert_eq!(
            reasons,
            vec![
                SkipReason::MissingFundIdentifier,
                SkipReason::MissingFundName
            ]
        );
    }

    #[test]
    fn exi_090_two_secu_rows_with_the_same_identifier_are_one_fund() {
        let rows = [
            vec![s("75"), s("Fund 75")],
            vec![s("75"), s("Fund 75 again")],
            vec![s("93"), s("Fund 93")],
        ];

        let funds =
            ExcelParserService::funds_from_rows(rows.iter().map(Vec::as_slice), &mut issues());

        let names: Vec<&str> = funds.iter().map(|f| f.fund_name.as_str()).collect();
        assert_eq!(names, vec!["Fund 75", "Fund 93"]);
    }

    // --- ColIdx::from_header_row ---

    /// A monthly sheet's header, and a row of it: CODE, NOM, NOM SECU, CAISSE,
    /// ADRESSE, TARIF, DATE, ENVOI, T, REMBSE.
    fn monthly_row(name: &str, amount: &str, date: &str, rembse: &str) -> Vec<calamine::Data> {
        vec![
            s("1234567890123"),
            s(name),
            s(""),
            s(""),
            s(""),
            s(amount),
            s(date),
            s(""),
            s(""),
            s(rembse),
        ]
    }

    /// Parses one row against Marie Dupont's patient sheet; returns it and the report.
    fn parse_row(row: &[calamine::Data]) -> (Option<ExcelProcedure>, Vec<SkippedRow>) {
        let by_ssn = HashMap::from([("1234567890123".to_string(), "p-1".to_string())]);
        let by_name = HashMap::from([("marie dupont".to_string(), "p-1".to_string())]);
        parse_row_full(row, &by_ssn, &by_name, &HashMap::new())
    }

    /// Parses one row against the given lookups.
    fn parse_row_full(
        row: &[calamine::Data],
        by_ssn: &HashMap<String, String>,
        by_name: &HashMap<String, String>,
        without_ssn: &HashMap<String, String>,
    ) -> (Option<ExcelProcedure>, Vec<SkippedRow>) {
        let header: Vec<calamine::Data> = [
            "CODE", "NOM", "NOM SECU", "CAISSE", "ADRESSE", "TARIF", "DATE", "ENVOI", "T", "REMBSE",
        ]
        .iter()
        .map(|h| s(h))
        .collect();
        let idx = ColIdx::from_header_row(&header).expect("header");
        let funds = HashMap::new();
        let lookups = RowLookups {
            patient_by_ssn: by_ssn,
            patient_by_name: by_name,
            patient_without_ssn_by_name: without_ssn,
            fund_by_identifier: &funds,
        };
        let mut issues = ParsingIssues {
            skipped_rows: vec![],
            missing_sheets: vec![],
        };
        let procedure =
            ExcelParserService::procedure_from_row(row, &idx, "Jan", 4, &lookups, &mut issues);
        (procedure, issues.skipped_rows)
    }

    /// EXI-220 (#621): "missing sheets" names the monthly sheets only, never the
    /// patient or fund sheet.
    #[cfg(feature = "dev-fixtures")]
    #[tokio::test]
    async fn test_621_exi_220_missing_sheets_name_monthly_sheets_only() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("only_january.xlsx");
        let mut workbook = rust_xlsxwriter::Workbook::new();
        let sheet = workbook.add_worksheet();
        sheet.set_name("Jan").expect("name");
        for (col, label) in [
            "CODE", "NOM", "NOM SECU", "CAISSE", "ADRESSE", "TARIF", "DATE",
        ]
        .iter()
        .enumerate()
        {
            sheet.write_string(0, col as u16, *label).expect("header");
        }
        workbook.save(&path).expect("save");

        let parsed = ExcelParserService::parse_excel(&path)
            .await
            .expect("parses");

        let missing = parsed.parsing_issues.missing_sheets;
        assert!(!missing.contains(&codec::PATIENTE_SHEET.to_string()));
        assert!(!missing.contains(&codec::SECU_SHEET.to_string()));
        assert!(!missing.contains(&"Jan".to_string()));
        assert!(missing.contains(&"Fév".to_string()));
    }

    /// EXI-030, EXI-080 (#751): with no `Patiente` sheet, the monthly rows'
    /// patients are read with their SSN's spaces removed, one patient per SSN.
    #[cfg(feature = "dev-fixtures")]
    #[tokio::test]
    async fn exi_030_monthly_sheet_patients_read_an_ssn_typed_with_spaces() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("no_patient_sheet.xlsx");
        let mut workbook = rust_xlsxwriter::Workbook::new();
        let sheet = workbook.add_worksheet();
        sheet.set_name("Jan").expect("name");
        let rows = [
            [
                "CODE", "NOM", "NOM SECU", "CAISSE", "ADRESSE", "TARIF", "DATE",
            ],
            [
                "1 23 45 67 890 123",
                "Patient A",
                "",
                "",
                "",
                "50",
                "15/01/2026",
            ],
            ["1234567890123", "Patient A", "", "", "", "50", "16/01/2026"],
        ];
        for (r, row) in rows.iter().enumerate() {
            for (c, value) in row.iter().enumerate() {
                sheet
                    .write_string(r as u32, c as u16, *value)
                    .expect("cell");
            }
        }
        workbook.save(&path).expect("save");

        let parsed = ExcelParserService::parse_excel(&path)
            .await
            .expect("parses");

        let patients: Vec<(&str, &str)> = parsed
            .patients
            .iter()
            .map(|p| (p.name.as_str(), p.ssn.as_str()))
            .collect();
        assert_eq!(patients, vec![("Patient A", "1234567890123")]);
    }

    #[test]
    fn test_621_exi_020_a_row_with_an_empty_date_is_reported() {
        let (procedure, skipped) = parse_row(&monthly_row("Marie Dupont", "50", "", ""));

        assert!(procedure.is_none());
        assert_eq!(
            skipped,
            vec![SkippedRow {
                sheet: "Jan".to_string(),
                row_number: 4,
                reason: SkipReason::MissingDate,
            }]
        );
    }

    #[test]
    fn exi_030_a_procedure_row_ssn_typed_with_spaces_finds_its_patient() {
        // A name the patient sheet does not hold, so only the SSN can match.
        let mut row = monthly_row("Paul Inconnu", "50", "15/01/2026", "");
        row[0] = s("1 23\u{a0}45 67 890 123");

        let (procedure, skipped) = parse_row(&row);

        assert_eq!(skipped, vec![]);
        let procedure = procedure.expect("parsed");
        assert_eq!(procedure.patient_temp_id, "p-1");
    }

    #[test]
    fn exi_032_a_row_ssn_no_patient_holds_goes_to_a_patient_without_ssn_by_name() {
        let by_ssn = HashMap::new();
        let by_name = HashMap::from([("marie dupont".to_string(), "p-2".to_string())]);
        for code in ["9876543210987", "9 87 65 43 210 987"] {
            let mut row = monthly_row("Marie Dupont", "50", "15/01/2026", "");
            row[0] = s(code);

            let (procedure, skipped) = parse_row_full(&row, &by_ssn, &by_name, &by_name);

            assert_eq!(skipped, vec![], "{code}");
            let procedure = procedure.expect("parsed");
            assert_eq!(procedure.patient_temp_id, "p-2");
        }
    }

    #[test]
    fn exi_032_a_patient_of_the_same_name_with_an_ssn_does_not_hide_the_one_without() {
        // Two parsed "Marie Dupont": p-1 holds an SSN and was read last, so the
        // name map names it; p-2 has none.
        let by_ssn = HashMap::from([("1234567890123".to_string(), "p-1".to_string())]);
        let by_name = HashMap::from([("marie dupont".to_string(), "p-1".to_string())]);
        let without_ssn = HashMap::from([("marie dupont".to_string(), "p-2".to_string())]);
        let mut row = monthly_row("Marie Dupont", "50", "15/01/2026", "");
        row[0] = s("9876543210987");

        let (procedure, skipped) = parse_row_full(&row, &by_ssn, &by_name, &without_ssn);

        assert_eq!(skipped, vec![]);
        let procedure = procedure.expect("parsed");
        assert_eq!(procedure.patient_temp_id, "p-2");
    }

    #[test]
    fn exi_032_a_row_ssn_no_patient_holds_never_goes_to_one_of_the_same_name_with_another_ssn() {
        // Marie Dupont holds 1234567890123; the row names her with another SSN.
        let mut row = monthly_row("Marie Dupont", "50", "15/01/2026", "");
        row[0] = s("9 87 65 43 210 987");

        let (procedure, skipped) = parse_row(&row);

        assert!(procedure.is_none());
        assert_eq!(
            skipped[0].reason,
            SkipReason::PatientNotFound {
                name: "Marie Dupont".to_string()
            }
        );
    }

    #[test]
    fn test_621_exi_020_a_row_too_short_for_its_date_is_reported() {
        let (procedure, skipped) = parse_row(&[s("1234567890123"), s("Marie Dupont")]);

        assert!(procedure.is_none());
        assert_eq!(
            skipped[0].reason,
            SkipReason::InsufficientColumns { needed: 7 }
        );
    }

    #[test]
    fn test_621_exi_020_each_parse_time_cause_is_reported() {
        let cases = [
            (
                monthly_row("", "50", "15/01/2026", ""),
                SkipReason::MissingPatientName,
            ),
            (
                monthly_row("Paul Inconnu", "50", "15/01/2026", ""),
                SkipReason::PatientNotFound {
                    name: "Paul Inconnu".to_string(),
                },
            ),
            (
                monthly_row("Marie Dupont", "abc", "15/01/2026", ""),
                SkipReason::InvalidAmount {
                    value: "abc".to_string(),
                },
            ),
        ];
        for (row, reason) in cases {
            // An unknown SSN, so the name decides.
            let mut row = row;
            row[0] = s("");
            let (procedure, skipped) = parse_row(&row);
            assert!(procedure.is_none(), "{reason:?}");
            assert_eq!(skipped[0].reason, reason);
        }

        let mut with_fund = monthly_row("Marie Dupont", "50", "15/01/2026", "");
        with_fund[3] = s("99");
        let (_, skipped) = parse_row(&with_fund);
        assert_eq!(
            skipped[0].reason,
            SkipReason::FundNotFound {
                identifier: "99".to_string()
            }
        );
    }

    #[test]
    fn test_621_exi_220_a_short_n_a_row_is_not_reported() {
        let (procedure, skipped) = parse_row(&[s("1234567890123"), s("#N/A")]);

        assert!(procedure.is_none());
        assert!(skipped.is_empty());
    }

    #[test]
    fn test_621_exi_220_an_empty_row_and_an_n_a_row_are_not_reported() {
        let (empty, empty_skips) = parse_row(&monthly_row("", "", "", ""));
        let (n_a, n_a_skips) = parse_row(&monthly_row("#N/A", "50", "not-a-date", ""));

        assert!(empty.is_none() && n_a.is_none());
        assert!(empty_skips.is_empty() && n_a_skips.is_empty());
    }

    #[test]
    fn test_621_exi_280_a_malformed_rembse_reaches_the_import_verbatim() {
        let (procedure, skipped) = parse_row(&monthly_row(
            "Marie Dupont",
            "50",
            "15/01/2026",
            "31/02/2026",
        ));

        assert!(skipped.is_empty());
        assert_eq!(
            procedure
                .expect("the row parses")
                .confirmed_payment_date
                .as_deref(),
            Some("31/02/2026")
        );
    }

    #[test]
    fn col_idx_parses_explicit_column_positions() {
        // All optional columns present; positions must be read from header, not defaulted
        let header = vec![
            s("CODE"),       // 0
            s("NOM"),        // 1 — patient always = 1
            s("NOM SECU"),   // 2
            s("CAISSE"),     // 3 → fund
            s("ADRESSE"),    // 4
            s("TARIF"),      // 5 → amount
            s("DATE"),       // 6 → date
            s("ENVOI"),      // 7
            s("T"),          // 8 → payment_method
            s("REMBSE"),     // 9 → confirmed_payment_date
            s("Versé"),      // 10 → paid_amount
            s("En attente"), // 11 → awaited_amount
        ];
        let col = ColIdx::from_header_row(&header).expect("valid header should parse");
        assert_eq!(col.fund, 3);
        assert_eq!(col.amount, 5);
        assert_eq!(col.date, 6);
        assert_eq!(col.payment_method, 8);
        assert_eq!(col.confirmed_payment_date, 9);
        assert_eq!(col.paid_amount, 10);
        assert_eq!(col.awaited_amount, 11);
        assert_eq!(col.patient, 1);
    }

    #[test]
    fn col_idx_applies_fund_relative_offsets_when_optional_columns_absent() {
        // Only the three required columns; optional columns should default to fund + fixed offset
        let header = vec![
            calamine::Data::Empty, // 0
            calamine::Data::Empty, // 1
            calamine::Data::Empty, // 2
            s("CAISSE"),           // 3 → fund
            calamine::Data::Empty, // 4
            s("TARIF"),            // 5 → amount
            s("DATE"),             // 6 → date
        ];
        let col = ColIdx::from_header_row(&header).expect("valid header should parse");
        // Defaults: T = fund+5, REMBSE = fund+6, Versé = fund+7, En attente = fund+8
        assert_eq!(col.payment_method, 8); // 3+5
        assert_eq!(col.confirmed_payment_date, 9); // 3+6
        assert_eq!(col.paid_amount, 10); // 3+7
        assert_eq!(col.awaited_amount, 11); // 3+8
    }

    #[test]
    fn col_idx_returns_none_when_required_column_missing() {
        // TARIF missing — amount cannot be located
        let header = vec![s("CAISSE"), s("DATE")];
        assert!(ColIdx::from_header_row(&header).is_none());
    }

    #[test]
    fn col_idx_returns_none_for_empty_header() {
        assert!(ColIdx::from_header_row(&[]).is_none());
    }

    #[test]
    fn col_idx_column_matching_is_case_insensitive_for_required_columns() {
        let header = vec![s("caisse"), s("tarif"), s("date")];
        assert!(ColIdx::from_header_row(&header).is_some());
    }

    // --- ExcelParserService::is_excel_error ---

    #[test]
    fn is_excel_error_detects_div_zero() {
        assert!(ExcelParserService::is_excel_error("#DIV/0!"));
    }

    #[test]
    fn is_excel_error_detects_n_a() {
        assert!(ExcelParserService::is_excel_error("#N/A"));
    }

    #[test]
    fn is_excel_error_detects_ref_error() {
        assert!(ExcelParserService::is_excel_error("#REF!"));
    }

    #[test]
    fn is_excel_error_rejects_normal_cell_value() {
        assert!(!ExcelParserService::is_excel_error("CPAM"));
    }

    #[test]
    fn is_excel_error_rejects_hash_without_bang_and_not_na() {
        // Starts with # but neither ends with ! nor equals "#N/A"
        assert!(!ExcelParserService::is_excel_error("#UNKNOWN"));
    }

    #[test]
    fn is_excel_error_trims_surrounding_whitespace() {
        assert!(ExcelParserService::is_excel_error("  #DIV/0!  "));
    }

    // --- ExcelParserService::parse_excel (integration: file system) ---

    #[tokio::test]
    async fn parse_excel_returns_invalid_format_for_nonexistent_file() {
        let result =
            ExcelParserService::parse_excel(Path::new("/path/to/nonexistent/file.xlsx")).await;
        assert!(matches!(
            result.unwrap_err(),
            ExcelImportError::InvalidFormat
        ));
    }

    #[test]
    fn test_ensure_under_cap_refuses_a_file_above_the_cap_only() {
        let mut file = tempfile::tempfile().unwrap();
        std::io::Write::write_all(&mut file, b"12345").unwrap();

        assert!(ExcelParserService::ensure_under_cap(&file, 5).is_ok());
        assert!(matches!(
            ExcelParserService::ensure_under_cap(&file, 4),
            Err(ExcelImportError::InvalidFormat)
        ));
    }

    #[tokio::test]
    async fn parse_excel_returns_invalid_format_for_non_xlsx_file() {
        // Cargo.toml exists but is not an xlsx workbook: File::open succeeds,
        // Xlsx::new fails → InvalidFormat.
        let result = ExcelParserService::parse_excel(Path::new("Cargo.toml")).await;
        assert!(matches!(
            result.unwrap_err(),
            ExcelImportError::InvalidFormat
        ));
    }

    // --- A row's patient name (#789: EXI-020A, EXI-020B, EXI-031, EXI-080) ---

    fn reasons(skipped: &[SkippedRow]) -> Vec<SkipReason> {
        skipped.iter().map(|r| r.reason.clone()).collect()
    }

    #[test]
    fn exi_031_a_name_with_spaces_at_its_ends_finds_its_patient_with_no_code() {
        let mut row = monthly_row("  Marie Dupont ", "50", "15/01/2026", "");
        row[0] = s("");

        let (procedure, skipped) = parse_row(&row);

        assert_eq!(skipped, vec![]);
        let procedure = procedure.expect("parsed");
        assert_eq!(procedure.patient_temp_id, "p-1");
    }

    #[test]
    fn exi_031_a_spaced_name_with_an_excel_error_code_finds_its_patient() {
        let mut row = monthly_row("Marie Dupont  ", "50", "15/01/2026", "");
        row[0] = s("#REF!");

        let (procedure, skipped) = parse_row(&row);

        assert_eq!(skipped, vec![]);
        let procedure = procedure.expect("parsed");
        assert_eq!(procedure.patient_temp_id, "p-1");
    }

    #[test]
    fn exi_031_a_spaced_name_with_an_invalid_code_finds_the_code_suffixed_patient() {
        let by_name = HashMap::from([("marie dupont (code: 12ab)".to_string(), "p-3".to_string())]);
        let mut row = monthly_row(" Marie Dupont ", "50", "15/01/2026", "");
        row[0] = s("12AB");

        let (procedure, skipped) = parse_row_full(&row, &HashMap::new(), &by_name, &HashMap::new());

        assert_eq!(skipped, vec![]);
        let procedure = procedure.expect("parsed");
        assert_eq!(procedure.patient_temp_id, "p-3");
    }

    #[test]
    fn exi_020a_an_excel_error_name_other_than_n_a_is_reported_as_a_missing_name() {
        for name in ["#REF!", " #DIV/0! "] {
            let row = monthly_row(name, "50", "15/01/2026", "");

            let (procedure, skipped) = parse_row(&row);

            assert!(procedure.is_none(), "{name}");
            assert_eq!(
                reasons(&skipped),
                vec![SkipReason::MissingPatientName],
                "{name}"
            );
        }
    }

    #[test]
    fn exi_020a_a_whitespace_only_name_is_reported_as_a_missing_name() {
        let row = monthly_row("   ", "50", "15/01/2026", "");

        let (procedure, skipped) = parse_row(&row);

        assert!(procedure.is_none());
        assert_eq!(reasons(&skipped), vec![SkipReason::MissingPatientName]);
    }

    #[test]
    fn exi_020a_an_excel_error_name_with_a_bad_date_is_reported_under_the_date() {
        let row = monthly_row("#REF!", "50", "not a date", "");

        let (procedure, skipped) = parse_row(&row);

        assert!(procedure.is_none());
        assert_eq!(
            reasons(&skipped),
            vec![SkipReason::UnrecognizedDateFormat {
                value: "not a date".to_string()
            }]
        );
    }

    #[test]
    fn exi_020a_a_short_row_with_an_excel_error_name_is_reported_as_short() {
        let row = vec![s("1234567890123"), s("#REF!"), s(""), s("")];

        let (procedure, skipped) = parse_row(&row);

        assert!(procedure.is_none());
        assert_eq!(
            reasons(&skipped),
            vec![SkipReason::InsufficientColumns { needed: 7 }]
        );
    }

    #[test]
    fn exi_020b_a_patiente_row_with_an_excel_error_name_is_reported_n_a_is_not() {
        let rows = [
            patient_row("#REF!", "1234567890123"),
            patient_row("#N/A", "2234567890123"),
        ];
        let mut report = issues();

        let patients =
            ExcelParserService::patients_from_rows(rows.iter().map(Vec::as_slice), &mut report);

        assert!(patients.is_empty());
        assert_eq!(
            reasons(&report.skipped_rows),
            vec![SkipReason::MissingPatientName]
        );
        assert_eq!(report.skipped_rows[0].row_number, 1);
    }

    #[test]
    fn exi_020b_a_short_patiente_row_is_reported_for_its_column_count() {
        let rows = [vec![s("Patient A"), s(""), s("1234567890123")]];
        let mut report = issues();

        let patients =
            ExcelParserService::patients_from_rows(rows.iter().map(Vec::as_slice), &mut report);

        assert!(patients.is_empty());
        assert_eq!(
            reasons(&report.skipped_rows),
            vec![SkipReason::InsufficientColumns { needed: 4 }]
        );
    }

    #[test]
    fn exi_020b_an_empty_or_whitespace_only_patiente_name_is_reported_as_missing() {
        let rows = [
            patient_row("", "1234567890123"),
            patient_row("   ", "2234567890123"),
        ];
        let mut report = issues();

        let patients =
            ExcelParserService::patients_from_rows(rows.iter().map(Vec::as_slice), &mut report);

        assert!(patients.is_empty());
        assert_eq!(
            reasons(&report.skipped_rows),
            vec![
                SkipReason::MissingPatientName,
                SkipReason::MissingPatientName
            ]
        );
    }

    #[test]
    fn exi_020a_the_patient_is_reported_before_the_fund() {
        let mut row = monthly_row("Paul Inconnu", "50", "15/01/2026", "");
        row[0] = s("");
        row[3] = s("999");

        let (_, skipped) = parse_row(&row);

        assert_eq!(
            reasons(&skipped),
            vec![SkipReason::PatientNotFound {
                name: "Paul Inconnu".to_string()
            }]
        );
    }

    #[test]
    fn exi_020a_the_fund_is_reported_before_the_amount() {
        let mut row = monthly_row("Marie Dupont", "abc", "15/01/2026", "");
        row[3] = s("999");

        let (_, skipped) = parse_row(&row);

        assert_eq!(
            reasons(&skipped),
            vec![SkipReason::FundNotFound {
                identifier: "999".to_string()
            }]
        );
    }

    #[test]
    fn exi_030b_a_whitespace_only_code_finds_the_patient_by_name() {
        let mut row = monthly_row("Marie Dupont", "50", "15/01/2026", "");
        row[0] = s("   ");

        let (procedure, skipped) = parse_row(&row);

        assert_eq!(skipped, vec![]);
        let procedure = procedure.expect("parsed");
        assert_eq!(procedure.patient_temp_id, "p-1");
    }

    #[test]
    fn exi_080_patient_not_found_carries_the_trimmed_name() {
        let mut row = monthly_row("  Paul Inconnu ", "50", "15/01/2026", "");
        row[0] = s("");

        let (_, skipped) = parse_row(&row);

        assert_eq!(
            reasons(&skipped),
            vec![SkipReason::PatientNotFound {
                name: "Paul Inconnu".to_string()
            }]
        );
    }
}
