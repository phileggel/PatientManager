use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use specta::Type;

// =============================================================================
// IFC codec — data mapping
// =============================================================================
//
// The constants below describe the source document's data mapping — which
// sheet holds what, which header label corresponds to which field, where
// each fixed-position field lives, and which cell value means "absence".
// Both the production parser (which scans for these strings) and the dev
// fixture generator (which writes these strings) reference this module.
//
// Validation rules, fallback offsets, parser-emitted strings, and any
// optional/heuristic behavior stay inside the parser — the codec is
// data-mapping only. The round-trip integration test (IFC-021) catches any
// drift between parser and writer for things that are NOT centralised here.

/// Sheet name carrying the patients list. Header-less; data rows from row 0.
pub const PATIENTE_SHEET: &str = "Patiente";

/// Sheet name carrying the funds list. Header-less; data rows from row 0.
pub const SECU_SHEET: &str = "Secu";

/// Canonical monthly sheet names paired with their accepted variations.
/// The first element of each pair is the canonical name written by the
/// generator and stored in `ExcelProcedure.sheet_month`. The variations
/// are alternative names the parser also accepts when reading.
pub const MONTHLY_SHEET_VARIATIONS: &[(&str, &[&str])] = &[
    ("Jan", &["Jan", "Janvier"]),
    ("Fév", &["Fév", "Février"]),
    ("Mars", &["Mars"]),
    ("Avr", &["Avr", "Avril"]),
    ("Mai", &["Mai"]),
    ("Juin", &["Juin"]),
    ("Juil", &["Juil", "Juillet"]),
    ("Août", &["Août", "Aout"]),
    ("Sep", &["Sep", "Sept", "Septembre"]),
    ("Oct", &["Oct", "Octobre"]),
    ("Nov", &["Nov", "Novembre"]),
    ("Déc", &["Déc", "Décembre"]),
];

/// Canonical sheet name → 1-based month ordinal. Matches the canonical
/// entries in `MONTHLY_SHEET_VARIATIONS`. EXI-281 uses this to validate
/// that a `procedure_date` falls in the source sheet's nominal month.
pub const CANONICAL_SHEET_MONTH: &[(&str, u32)] = &[
    ("Jan", 1),
    ("Fév", 2),
    ("Mars", 3),
    ("Avr", 4),
    ("Mai", 5),
    ("Juin", 6),
    ("Juil", 7),
    ("Août", 8),
    ("Sep", 9),
    ("Oct", 10),
    ("Nov", 11),
    ("Déc", 12),
];

/// Look up the 1-based month ordinal for a canonical sheet name.
/// Returns `None` if the name is not a canonical monthly sheet — callers
/// MUST handle this case (typically a soft skip; never a panic).
pub fn sheet_nominal_month(sheet: &str) -> Option<u32> {
    CANONICAL_SHEET_MONTH
        .iter()
        .find(|(canonical, _)| *canonical == sheet)
        .map(|(_, month)| *month)
}

/// Header labels of the monthly procedure sheets, plus the patient column's
/// fixed position. Fallback offsets for absent optional labels are NOT here
/// — they are parser fallback logic, not data mapping.
pub mod monthly_header {
    // Compared trimmed, case and accents ignored (EXI-017).

    // --- Required labels. ---

    /// Header label for the fund-identifier column.
    pub const FUND: &str = "CAISSE";
    /// Header label for the procedure-amount column (in euros).
    pub const AMOUNT: &str = "TARIF";
    /// Header label for the procedure-date column.
    pub const DATE: &str = "DATE";

    // --- Optional labels. ---

    /// Header label for the payment-method column.
    pub const PAYMENT_METHOD: &str = "T";
    /// Header label for the confirmed-payment-date column.
    pub const CONFIRMED_PAYMENT_DATE: &str = "REMBSE";

    /// Header label for the paid-amount column (in euros).
    pub const PAID_AMOUNT: &str = "Versé";
    /// Header label for the awaited-amount column (in euros).
    pub const AWAITED_AMOUNT: &str = "En attente";

    // --- Fixed positions. ---

    /// The parser always reads patient name from this column index,
    /// regardless of the header layout. The writer emits the patient
    /// name at the same column.
    pub const PATIENT_COL: usize = 1;
}

/// Cell value the parser treats as "no fund" alongside `""`. The dev
/// generator emits this value for `latest_fund: None` on Patiente rows.
pub const NO_FUND_PLACEHOLDER: &str = "0";

// =============================================================================
// IFC codec — typed data structures
// =============================================================================

/// Parsed patient data from Excel Patiente sheet
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct ExcelPatient {
    pub temp_id: String,
    pub name: String,
    pub ssn: String,
    pub latest_fund: Option<String>,
}

/// Parsed fund data from Excel Secu sheet
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct ExcelFund {
    pub temp_id: String,
    pub fund_identifier: String,
    pub fund_name: String,
    pub fund_address: Option<String>,
}

/// Parsed procedure data from Excel monthly sheets
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct ExcelProcedure {
    pub patient_temp_id: String,
    /// The name typed in the row, on one line: the report's (EXI-220).
    pub patient_name: String,
    pub fund_temp_id: Option<String>,
    pub procedure_type_tmp_id: String,
    pub amount: i64,
    pub procedure_date: String,
    pub sheet_month: String,
    pub payment_method: Option<String>,
    pub confirmed_payment_date: Option<String>,
    pub paid_amount: Option<i64>,
    pub awaited_amount: Option<i64>,
    /// 1-based row index in the source sheet. Transport metadata — excluded
    /// from codec round-trip equality per IFC-026. Populated by the parser
    /// when reading; the dev generator assigns from output position.
    pub source_row: u32,
}

/// Why a row was skipped during Excel parsing (EXI-020/220) or import
/// execution (EXI-280/281/290).
///
/// Wire shape: `{ "code": "<Variant>", ...params }` — the frontend translates
/// the code through its i18n pipeline; the backend authors no display text.
/// Params carry the offending cell values the report table shows; the sheet
/// name lives on the enclosing [`SkippedRow`], so sheet-related variants do
/// not repeat it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
#[serde(tag = "code")]
pub enum SkipReason {
    /// EXI-020 — the sheet row has fewer columns than the layout requires.
    InsufficientColumns {
        needed: u32,
    },
    MissingPatientName,
    MissingFundIdentifier,
    MissingFundName,
    /// EXI-220 — the date cell matches no accepted format.
    UnrecognizedDateFormat {
        value: String,
    },
    /// EXI-023 — the text of the date cell has a date's format, and names no day.
    DayDoesNotExist {
        value: String,
    },
    /// EXI-020 — the date cell is empty.
    MissingDate,
    /// The row references a patient absent from the parsed patient sheet.
    PatientNotFound {
        name: String,
    },
    /// The row references a fund absent from the parsed fund sheet.
    FundNotFound {
        identifier: String,
    },
    InvalidAmount {
        value: String,
    },
    /// EXI-020 — the amount paid is filled, and is no number.
    InvalidPaidAmount {
        value: String,
    },
    /// EXI-018 — an optional column of the sheet, not a row: its title is not found, and
    /// another one is at its usual place.
    ColumnNotRead {
        title: String,
    },
    /// EXI-280 — procedure_date does not parse as `YYYY-MM-DD`.
    InvalidProcedureDate {
        value: String,
    },
    /// EXI-280 — confirmed_payment_date does not parse as `YYYY-MM-DD`.
    InvalidConfirmedPaymentDate {
        value: String,
    },
    /// EXI-281 (defensive) — the sheet name maps to no nominal month.
    UnknownSheetName,
    /// EXI-281 — `procedure_date` is not in the sheet's nominal month of the workbook's year.
    DateOutsideSheetMonth {
        date: String,
    },
    /// EXI-150 — no procedure type is mapped for this amount.
    UnmappedAmount {
        amount: i64,
    },
    /// EXI-160 — the row's month (YYYY-MM) is blocked.
    MonthBlocked {
        month: String,
    },
    /// EXI-290 — the row's patient reference matches no patient of the workbook.
    PatientNotResolved,
    /// EXI-033 — several persons have the row's name, and it has no SSN.
    NameShared {
        name: String,
    },
    /// EXI-083 — no record of the row's name has the row's SSN.
    SsnNotOnRecord {
        name: String,
    },
}

impl SkipReason {
    /// EXI-018, EXI-211 — a column not read is reported on the header row, and skips no row.
    pub fn is_about_a_row(&self) -> bool {
        !matches!(self, Self::ColumnNotRead { .. })
    }

    /// EXI-020, EXI-023 — whether the row's date leaves it out.
    pub fn is_about_the_date(&self) -> bool {
        matches!(
            self,
            SkipReason::MissingDate
                | SkipReason::DayDoesNotExist { .. }
                | SkipReason::UnrecognizedDateFormat { .. }
        )
    }

    /// Stable variant code for `tracing` fields. Never includes payload
    /// values, so PII-bearing variants (the patient name in
    /// [`SkipReason::PatientNotFound`]) stay out of the logs.
    pub fn code(&self) -> &'static str {
        match self {
            SkipReason::InsufficientColumns { .. } => "InsufficientColumns",
            SkipReason::MissingPatientName => "MissingPatientName",
            SkipReason::MissingFundIdentifier => "MissingFundIdentifier",
            SkipReason::MissingFundName => "MissingFundName",
            SkipReason::UnrecognizedDateFormat { .. } => "UnrecognizedDateFormat",
            SkipReason::DayDoesNotExist { .. } => "DayDoesNotExist",
            SkipReason::MissingDate => "MissingDate",
            SkipReason::PatientNotFound { .. } => "PatientNotFound",
            SkipReason::FundNotFound { .. } => "FundNotFound",
            SkipReason::InvalidAmount { .. } => "InvalidAmount",
            SkipReason::InvalidPaidAmount { .. } => "InvalidPaidAmount",
            SkipReason::ColumnNotRead { .. } => "ColumnNotRead",
            SkipReason::InvalidProcedureDate { .. } => "InvalidProcedureDate",
            SkipReason::InvalidConfirmedPaymentDate { .. } => "InvalidConfirmedPaymentDate",
            SkipReason::UnknownSheetName => "UnknownSheetName",
            SkipReason::DateOutsideSheetMonth { .. } => "DateOutsideSheetMonth",
            SkipReason::UnmappedAmount { .. } => "UnmappedAmount",
            SkipReason::MonthBlocked { .. } => "MonthBlocked",
            SkipReason::PatientNotResolved => "PatientNotResolved",
            SkipReason::NameShared { .. } => "NameShared",
            SkipReason::SsnNotOnRecord { .. } => "SsnNotOnRecord",
        }
    }
}

/// Information about a skipped row during parsing
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct SkippedRow {
    pub sheet: String,
    pub row_number: u32,
    /// The name typed in the row, on one line; `None` for a missing one, for a fund's row and
    /// for a column not read (EXI-220).
    pub patient_name: Option<String>,
    pub reason: SkipReason,
}

/// Why no row of a month was read (EXI-220).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
#[serde(tag = "code")]
pub enum UnreadSheetReason {
    /// EXI-015 — the workbook lists several sheets for the month: their names, in its order.
    SeveralSheets { names: Vec<String> },
    /// EXI-016 — the sheet has no header row: its name in the workbook.
    NoHeaderRow { name: String },
}

impl UnreadSheetReason {
    /// Stable variant code for `tracing` fields.
    pub fn code(&self) -> &'static str {
        match self {
            UnreadSheetReason::SeveralSheets { .. } => "SeveralSheets",
            UnreadSheetReason::NoHeaderRow { .. } => "NoHeaderRow",
        }
    }
}

/// A month the workbook has a sheet for, of which nothing was read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct UnreadSheet {
    /// Canonical sheet name, as in `ExcelProcedure.sheet_month`.
    pub month: String,
    pub reason: UnreadSheetReason,
}

/// Parsing issues encountered during Excel file parsing
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct ParsingIssues {
    pub skipped_rows: Vec<SkippedRow>,
    pub missing_sheets: Vec<String>,
    /// In month order.
    pub unread_sheets: Vec<UnreadSheet>,
}

/// The valid SSN a monthly row holds beside its patient's name, whatever becomes of
/// the row (EXI-034).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct RowSsn {
    pub sheet: String,
    /// 1-based, excluded from the round-trip equality as `source_row` is (IFC-026).
    pub row_number: u32,
    pub name: String,
    pub ssn: String,
}

/// Parsed Excel file containing all extracted data
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct ParsedExcelData {
    pub patients: Vec<ExcelPatient>,
    /// EXI-035 — false when the monthly rows gave the patients.
    pub patients_listed: bool,
    pub row_ssns: Vec<RowSsn>,
    pub funds: Vec<ExcelFund>,
    pub procedures: Vec<ExcelProcedure>,
    pub parsing_issues: ParsingIssues,
}

/// Parse a text date string in common formats to ISO 8601 (YYYY-MM-DD).
///
/// Tries the following formats in order: DD/MM/YYYY, D/M/YYYY, YYYY-MM-DD, DD-MM-YYYY.
/// Returns None if no format matches, or if the year is not written in four digits
/// (EXI-021): chrono reads `26` as the year 26.
pub fn parse_text_date_to_iso(text: &str) -> Option<String> {
    let is_year = |part: &str| part.len() == 4 && part.bytes().all(|b| b.is_ascii_digit());
    if !text.split(['/', '-']).any(is_year) {
        return None;
    }
    let formats = ["%d/%m/%Y", "%Y-%m-%d", "%d-%m-%Y"];
    for fmt in &formats {
        if let Ok(date) = NaiveDate::parse_from_str(text, fmt) {
            return Some(date.format("%Y-%m-%d").to_string());
        }
    }
    None
}

/// EXI-023 — whether a text is written exactly in a format of EXI-020, its day existing or not.
pub(crate) fn has_date_format(text: &str) -> bool {
    let has_digits = |part: &&str, count: std::ops::RangeInclusive<usize>| {
        count.contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit())
    };
    ['/', '-'].into_iter().any(|separator| {
        let parts: Vec<&str> = text.split(separator).collect();
        let [first, month, last] = parts.as_slice() else {
            return false;
        };
        let is_day_first = has_digits(first, 1..=2) && has_digits(last, 4..=4);
        let is_year_first = separator == '-' && has_digits(first, 4..=4) && has_digits(last, 1..=2);
        has_digits(month, 1..=2) && (is_day_first || is_year_first)
    })
}

/// The day of a cell Excel holds as a date, in ISO 8601 (YYYY-MM-DD), whether the
/// workbook counts from 1900 or from 1904. `None` for a time without a day.
pub fn convert_excel_date_to_iso(date: &calamine::ExcelDateTime) -> Option<String> {
    if !date.is_datetime() || date.as_f64() < 1.0 {
        return None;
    }
    let (year, month, day, ..) = date.to_ymd_hms_milli();
    NaiveDate::from_ymd_opt(year.into(), month.into(), day.into())
        .map(|day| day.format("%Y-%m-%d").to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    // --- parse_text_date_to_iso ---

    #[test]
    fn exi_021_a_year_not_written_in_four_digits_is_no_date() {
        for text in [
            "24/12/26",
            "24-12-26",
            "26-12-24",
            "24/12/026",
            "24/12/+026",
        ] {
            assert_eq!(parse_text_date_to_iso(text), None, "{text}");
        }
    }

    #[test]
    fn parse_date_dd_slash_mm_slash_yyyy() {
        assert_eq!(
            parse_text_date_to_iso("25/04/2025"),
            Some("2025-04-25".to_string())
        );
    }

    #[test]
    fn parse_date_iso_passthrough() {
        assert_eq!(
            parse_text_date_to_iso("2025-04-25"),
            Some("2025-04-25".to_string())
        );
    }

    #[test]
    fn parse_date_dd_dash_mm_dash_yyyy() {
        assert_eq!(
            parse_text_date_to_iso("25-04-2025"),
            Some("2025-04-25".to_string())
        );
    }

    #[test]
    fn parse_date_invalid_string_returns_none() {
        assert!(parse_text_date_to_iso("not-a-date").is_none());
    }

    #[test]
    fn parse_date_empty_string_returns_none() {
        assert!(parse_text_date_to_iso("").is_none());
    }

    #[test]
    fn parse_date_partial_format_returns_none() {
        assert!(parse_text_date_to_iso("25/04").is_none());
    }

    // --- convert_excel_date_to_iso ---

    #[test]
    fn a_serial_number_is_the_day_excel_shows() {
        // Excel counts a 29 February 1900, serial 60, which is no real day.
        let cases = [
            (1.0, Some("1900-01-01")),
            (59.0, Some("1900-02-28")),
            (60.0, None),
            (61.0, Some("1900-03-01")),
            (45000.0, Some("2023-03-15")),
        ];
        for (serial, expected) in cases {
            let kind = calamine::ExcelDateTimeType::DateTime;
            let date = calamine::ExcelDateTime::new(serial, kind, false);
            assert_eq!(
                convert_excel_date_to_iso(&date).as_deref(),
                expected,
                "{serial}"
            );
        }
    }
}

#[cfg(test)]
mod skip_reason_tests {
    use super::*;
    use serde_json::{json, to_value};

    /// Every variant must emit `{ "code": ..., ...params }` on the wire and
    /// report the matching stable code for logs.
    #[test]
    fn each_variant_emits_its_code_and_payload() {
        let cases: Vec<(SkipReason, serde_json::Value)> = vec![
            (
                SkipReason::InsufficientColumns { needed: 4 },
                json!({ "code": "InsufficientColumns", "needed": 4 }),
            ),
            (
                SkipReason::MissingPatientName,
                json!({ "code": "MissingPatientName" }),
            ),
            (
                SkipReason::MissingFundIdentifier,
                json!({ "code": "MissingFundIdentifier" }),
            ),
            (
                SkipReason::MissingFundName,
                json!({ "code": "MissingFundName" }),
            ),
            (
                SkipReason::UnrecognizedDateFormat {
                    value: "not-a-date".into(),
                },
                json!({ "code": "UnrecognizedDateFormat", "value": "not-a-date" }),
            ),
            (
                SkipReason::PatientNotFound {
                    name: "Alice".into(),
                },
                json!({ "code": "PatientNotFound", "name": "Alice" }),
            ),
            (
                SkipReason::FundNotFound {
                    identifier: "440".into(),
                },
                json!({ "code": "FundNotFound", "identifier": "440" }),
            ),
            (
                SkipReason::InvalidAmount {
                    value: "abc".into(),
                },
                json!({ "code": "InvalidAmount", "value": "abc" }),
            ),
            (
                SkipReason::InvalidPaidAmount {
                    value: "45,50".into(),
                },
                json!({ "code": "InvalidPaidAmount", "value": "45,50" }),
            ),
            (
                SkipReason::ColumnNotRead {
                    title: "Versé".into(),
                },
                json!({ "code": "ColumnNotRead", "title": "Versé" }),
            ),
            (
                SkipReason::InvalidProcedureDate {
                    value: "31/12/2026".into(),
                },
                json!({ "code": "InvalidProcedureDate", "value": "31/12/2026" }),
            ),
            (
                SkipReason::InvalidConfirmedPaymentDate {
                    value: "garbage".into(),
                },
                json!({ "code": "InvalidConfirmedPaymentDate", "value": "garbage" }),
            ),
            (
                SkipReason::UnknownSheetName,
                json!({ "code": "UnknownSheetName" }),
            ),
            (
                SkipReason::DateOutsideSheetMonth {
                    date: "2026-02-15".into(),
                },
                json!({ "code": "DateOutsideSheetMonth", "date": "2026-02-15" }),
            ),
        ];

        for (reason, expected) in cases {
            let wire = to_value(&reason).unwrap();
            assert_eq!(wire, expected);
            assert_eq!(
                wire["code"],
                reason.code(),
                "code() must match the wire tag"
            );
            // Codec round trip: expected.json files deserialize back to the enum.
            let back: SkipReason = serde_json::from_value(wire).unwrap();
            assert_eq!(back, reason);
        }
    }
}
