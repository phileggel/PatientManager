use serde::Serialize;
use specta::Type;
use thiserror::Error;

/// Error surface for the Excel import use case.
///
/// A flat `#[serde(tag = "code")]` enum — NOT an untagged composite. The
/// error surface is coarse: skipped rows are
/// reported in-band via `ParsingIssues` / `skipped_rows`, never as
/// command errors, and infrastructure failures collapse to a single
/// catch-all (`ImportFailed` for execution, `DatabaseError` for the mapping
/// repo). There are no FE-meaningful bounded-context errors to wrap with
/// `#[from]`, so the use-case enum is the FE-facing type directly.
///
/// The frontend narrows on `code` per F27.
#[derive(Debug, Clone, PartialEq, Error, Serialize, Type)]
#[serde(tag = "code")]
pub enum ExcelImportError {
    /// `parse_excel_file` — the frontend-supplied path was rejected by the
    /// secure-path validator (missing, outside the allowed root, wrong
    /// extension, or not a regular file) or the home directory is unresolved.
    #[error("The selected path was rejected")]
    PathRejected,

    /// `parse_excel_file` — the file exists but cannot be opened or read as an
    /// xlsx workbook.
    #[error("The file is not a readable Excel workbook")]
    InvalidFormat,

    /// EXI-012 — a sheet the import reads spans too many cells: `sheet` as the
    /// workbook spells it, and `last_cell`, where it ends (`XFD1048576`).
    #[error("A sheet of the workbook is too large")]
    SheetTooLarge { sheet: String, last_cell: String },

    /// EXI-014 — the workbook lists a sheet the import reads, but its cells cannot
    /// all be read: `sheet` as the workbook spells it.
    #[error("A sheet of the workbook cannot be read")]
    SheetUnreadable { sheet: String },

    /// `parse_excel_file` — the reading of the workbook crashed before its end.
    #[error("The Excel file could not be parsed")]
    ParseError,

    /// `execute_excel_import` — the domain refused a patient of the workbook
    /// (EXI-179). Nothing was written (EXI-175).
    #[error("A patient of the workbook is invalid")]
    PatientInvalid,

    /// `execute_excel_import` — the domain refused a fund of the workbook
    /// (EXI-179). Nothing was written (EXI-175).
    #[error("A fund of the workbook is invalid")]
    FundInvalid,

    /// EXI-151 — the mapping names a procedure type that does not exist.
    #[error("The mapping names a procedure type that does not exist")]
    ProcedureTypeNotFound { procedure_type_id: String },

    /// EXI-174 — a month would lose more recorded procedures than the user confirmed. Nothing was
    /// written; the numbers are to be read again.
    #[error("A deletion was not confirmed")]
    DeletionNotConfirmed,

    /// `execute_excel_import` and `read_excel_sheets_to_import` — catch-all: a read or a
    /// write failed (EXI-169, EXI-179).
    /// Nothing was written (EXI-175). Logged at the call site; the wire surface
    /// carries no detail.
    #[error("The import could not be completed")]
    ImportFailed,

    /// `save_excel_amount_mappings` — a failure
    /// from the amount-mapping repository. Logged at the call site.
    #[error("An unexpected database error occurred")]
    DatabaseError,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, to_value};

    // reviewer-backend FP: name matches the gold sibling tests in
    // overpayment/error.rs and patient/error.rs — intentional (see PR #59).
    #[test]
    fn each_variant_emits_a_code() {
        // Unit variants must still emit their code (never null).
        let cases: &[(&str, ExcelImportError)] = &[
            ("PathRejected", ExcelImportError::PathRejected),
            ("InvalidFormat", ExcelImportError::InvalidFormat),
            ("ParseError", ExcelImportError::ParseError),
            ("PatientInvalid", ExcelImportError::PatientInvalid),
            ("FundInvalid", ExcelImportError::FundInvalid),
            (
                "DeletionNotConfirmed",
                ExcelImportError::DeletionNotConfirmed,
            ),
            ("ImportFailed", ExcelImportError::ImportFailed),
            ("DatabaseError", ExcelImportError::DatabaseError),
        ];
        for (code, variant) in cases {
            assert_eq!(
                to_value(variant).unwrap(),
                json!({ "code": code }),
                "variant {code} must serialize to {{\"code\": \"{code}\"}}",
            );
        }
    }

    #[test]
    fn exi_012_a_sheet_too_large_carries_its_name_and_last_cell() {
        let sent = to_value(ExcelImportError::SheetTooLarge {
            sheet: "Janvier".to_string(),
            last_cell: "XFD1048576".to_string(),
        })
        .unwrap();
        assert_eq!(
            sent,
            json!({ "code": "SheetTooLarge", "sheet": "Janvier", "last_cell": "XFD1048576" }),
        );
    }

    #[test]
    fn exi_014_an_unreadable_sheet_carries_its_name() {
        let sent = to_value(ExcelImportError::SheetUnreadable {
            sheet: "Patiente".to_string(),
        })
        .unwrap();
        assert_eq!(
            sent,
            json!({ "code": "SheetUnreadable", "sheet": "Patiente" })
        );
    }

    #[test]
    fn test_procedure_type_not_found_carries_the_type_id() {
        assert_eq!(
            to_value(ExcelImportError::ProcedureTypeNotFound {
                procedure_type_id: "type-1".to_string(),
            })
            .unwrap(),
            json!({ "code": "ProcedureTypeNotFound", "procedure_type_id": "type-1" }),
        );
    }
}
