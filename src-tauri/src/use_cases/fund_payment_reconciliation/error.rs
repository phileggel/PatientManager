use serde::Serialize;
use specta::Type;
use thiserror::Error;

use crate::context::fund::FundError;
use crate::context::patient::PatientError;
use crate::context::procedure::ProcedureError;

use super::split::{SplitInvalidReason, SplitPartInvalidReason};
use super::statement_copy::RealDataPlace;

/// Use-case-specific guards and catch-alls for fund-payment reconciliation.
///
/// Codes that do NOT belong to any single bounded context: the duplicate-batch
/// guards, the "nothing to process" guards, the wire date-range parse, the PDF
/// path-validation / extraction failures, and the catch-all for failures from
/// repositories the reconciliation service holds directly. Tagged with `code`
/// so each variant emits `{ "code": "..." }`.
#[derive(Debug, Clone, Error, Serialize, Type)]
#[serde(tag = "code")]
pub enum FundPaymentReconciliationTask {
    /// A payment of the validation is already imported (FPA-052): it was recorded
    /// after the statement was read.
    #[error("A payment of this validation is already imported")]
    PaymentAlreadyImported,

    /// The validation holds no candidate once its auto-corrections are planned.
    #[error("No valid candidates to process after applying corrections")]
    NoValidCandidatesAfterCorrections,

    /// A wire date (`start_date` / `end_date`) did not parse as `YYYY-MM-DD`.
    #[error("Invalid date range (expected YYYY-MM-DD)")]
    InvalidDateRange,

    /// The supplied PDF path was rejected by the path validator.
    #[error("PDF path rejected")]
    PdfPathRejected,

    /// Text extraction from the PDF failed.
    #[error("Failed to extract text from PDF")]
    PdfExtractionFailed,

    /// The PDF opened but holds no text: a scan, or a document printed to PDF
    /// with its letters drawn as shapes.
    #[error("PDF holds no extractable text")]
    PdfHasNoText,

    /// The PDF's text yields no PDF line to reconcile.
    #[error("No PDF line found in the PDF")]
    PdfHasNoLine,

    /// A split of a PDF line into procedures is refused (FPA-255, FPA-256): the split's
    /// own reasons, and each part's reasons at that part's position.
    #[error("Split is invalid: {reasons:?}, parts {parts:?}")]
    SplitInvalid {
        reasons: Vec<SplitInvalidReason>,
        parts: Vec<Vec<SplitPartInvalidReason>>,
    },

    /// A procedure carries both a dispute and an amount correction (FPA-211): a
    /// disputed amount keeps the billed amount, so the pair contradicts itself.
    #[error("Procedure {procedure_id} has a disputed amount and an amount correction")]
    DisputedAmountCorrected { procedure_id: String },

    /// A disputed paid amount is below zero, or not below the procedure's billed
    /// amount (FPA-212): a dispute records that the fund paid less than billed.
    #[error(
        "Procedure {procedure_id} has a disputed amount below zero or not below its billed amount"
    )]
    DisputedAmountOutOfRange { procedure_id: String },

    /// A procedure linked by hand to a line is on another line too, linked or matched (FPA-248).
    #[error("Procedure {procedure_id} is on several lines")]
    ProcedureLinkedTwice { procedure_id: String },

    /// A procedure linked by hand differs from its line, and the difference is neither
    /// corrected nor disputed (FPA-240B).
    #[error("Linked procedure {procedure_id} differs from its line")]
    LinkedProcedureDiffers { procedure_id: String },

    /// A line has no procedure, or procedures that do not add up to its amount (FPA-301).
    #[error("Line {line_index} and its procedures have different amounts")]
    LineAmountsDiffer { line_index: u32 },

    /// A matched procedure has another fund or date than its line, and the difference is
    /// not corrected (FPA-302).
    #[error("Matched procedure {procedure_id} differs from its line")]
    MatchedProcedureDiffers { procedure_id: String },

    /// One procedure is linked to several negative lines (FPA-243): the money it
    /// received is taken back once.
    #[error("Procedure {procedure_id} is linked to several negative lines")]
    RefundSourceLinkedTwice { procedure_id: String },

    /// The procedure linked to a negative line is unknown or cannot be refunded
    /// any more (REF-254).
    #[error("Procedure {procedure_id} cannot be linked to a negative line")]
    RefundSourceNotEligible { procedure_id: String },

    /// A linked line is not negative: it takes nothing back (REF-254).
    #[error("A linked line is not negative")]
    LinkedLineNotNegative,

    /// Failure from a repository the reconciliation service holds directly.
    /// Logged at the call site via `tracing::error!`; the wire surface carries
    /// no detail.
    #[error("An unexpected database error occurred")]
    DatabaseError,
}

/// Composite error for the fund-payment-reconciliation use case.
///
/// Holds ONLY `#[from]` wrappers — the three bounded-context enums it
/// orchestrates plus the use-case task sub-enum. Each carries its own
/// `#[serde(tag = "code")]`, so the untagged composite flattens to a single
/// `{ "code": "...", ... }` payload on the wire.
///
/// Multiple arms can emit `{ "code": "DatabaseError" }` (each BC enum + the
/// Task sub-enum); the collision is intentional — the frontend maps the single
/// code to one message. See `procedure_orchestration/error.rs` for the same
/// precedent.
#[derive(Debug, Error, Serialize, Type)]
#[serde(untagged)]
pub enum FundPaymentReconciliationError {
    #[error(transparent)]
    Fund(#[from] FundError),

    #[error(transparent)]
    Patient(#[from] PatientError),

    #[error(transparent)]
    Procedure(#[from] ProcedureError),

    #[error(transparent)]
    Task(#[from] FundPaymentReconciliationTask),
}

/// Why a statement has no anonymised copy, or why it is not saved (ASC). Tagged with
/// `code`; the detail is logged where it fails and never crosses the wire.
#[derive(Debug, Clone, PartialEq, Error, Serialize, Type)]
#[serde(tag = "code")]
pub enum StatementCopyError {
    /// The user's home folder could not be resolved (DGR-026).
    #[error("Cannot resolve the user home directory")]
    HomeUnresolved,

    /// The supplied PDF path was rejected by the path validator.
    #[error("PDF path rejected")]
    PdfPathRejected,

    /// ASC-031 — the file cannot be opened or read as a PDF.
    #[error("Failed to extract text from PDF")]
    PdfExtractionFailed,

    /// ASC-031 — no payment line and no unread line.
    #[error("The statement has nothing to copy")]
    NothingToCopy,

    /// ASC-030, ASC-034 — the copy still holds data of the database.
    #[error("The copy still holds real data in {} places", places.len())]
    HoldsRealData { places: Vec<RealDataPlace> },

    /// The destination was rejected by the path validator (ASC-032).
    #[error("The selected path was rejected")]
    PathRejected,

    /// The copy could not be made, or not be written.
    #[error("Failed to make or write the statement copy")]
    CopyFailed,

    /// The patients or the funds could not be read.
    #[error("An unexpected database error occurred")]
    DatabaseError,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, to_value};

    #[test]
    fn each_statement_copy_variant_emits_a_code() {
        use crate::use_cases::fund_payment_reconciliation::statement_copy::RealDataKind;

        let place = RealDataPlace {
            page: 1,
            line: 2,
            kind: RealDataKind::Ssn,
        };
        let refused = to_value(StatementCopyError::HoldsRealData {
            places: vec![place],
        })
        .unwrap();
        assert_eq!(
            refused,
            json!({ "code": "HoldsRealData", "places": [{ "page": 1, "line": 2, "kind": "Ssn" }] }),
        );
        for (err, code) in [
            (StatementCopyError::HomeUnresolved, "HomeUnresolved"),
            (StatementCopyError::PdfPathRejected, "PdfPathRejected"),
            (
                StatementCopyError::PdfExtractionFailed,
                "PdfExtractionFailed",
            ),
            (StatementCopyError::NothingToCopy, "NothingToCopy"),
            (StatementCopyError::PathRejected, "PathRejected"),
            (StatementCopyError::CopyFailed, "CopyFailed"),
            (StatementCopyError::DatabaseError, "DatabaseError"),
        ] {
            let value = to_value(&err).unwrap();
            assert_eq!(value, json!({ "code": code }));
        }
    }

    #[test]
    fn each_variant_emits_a_code() {
        let split: FundPaymentReconciliationError = FundPaymentReconciliationTask::SplitInvalid {
            reasons: vec![SplitInvalidReason::TotalMismatch],
            parts: vec![vec![], vec![SplitPartInvalidReason::DateOutOfRange]],
        }
        .into();
        assert_eq!(
            to_value(&split).unwrap(),
            json!({
                "code": "SplitInvalid",
                "reasons": ["TotalMismatch"],
                "parts": [[], ["DateOutOfRange"]],
            }),
        );

        // Task variant with a payload.
        let disputed: FundPaymentReconciliationError =
            FundPaymentReconciliationTask::DisputedAmountCorrected {
                procedure_id: "proc-1".to_string(),
            }
            .into();
        assert_eq!(
            to_value(&disputed).unwrap(),
            json!({ "code": "DisputedAmountCorrected", "procedure_id": "proc-1" }),
        );

        let out_of_range: FundPaymentReconciliationError =
            FundPaymentReconciliationTask::DisputedAmountOutOfRange {
                procedure_id: "proc-1".to_string(),
            }
            .into();
        assert_eq!(
            to_value(&out_of_range).unwrap(),
            json!({ "code": "DisputedAmountOutOfRange", "procedure_id": "proc-1" }),
        );

        let linked_twice: FundPaymentReconciliationError =
            FundPaymentReconciliationTask::ProcedureLinkedTwice {
                procedure_id: "proc-1".to_string(),
            }
            .into();
        assert_eq!(
            to_value(&linked_twice).unwrap(),
            json!({ "code": "ProcedureLinkedTwice", "procedure_id": "proc-1" }),
        );

        let differs: FundPaymentReconciliationError =
            FundPaymentReconciliationTask::LinkedProcedureDiffers {
                procedure_id: "proc-1".to_string(),
            }
            .into();
        assert_eq!(
            to_value(&differs).unwrap(),
            json!({ "code": "LinkedProcedureDiffers", "procedure_id": "proc-1" }),
        );

        let amounts: FundPaymentReconciliationError =
            FundPaymentReconciliationTask::LineAmountsDiffer { line_index: 3 }.into();
        assert_eq!(
            to_value(&amounts).unwrap(),
            json!({ "code": "LineAmountsDiffer", "line_index": 3 }),
        );

        let matched: FundPaymentReconciliationError =
            FundPaymentReconciliationTask::MatchedProcedureDiffers {
                procedure_id: "proc-1".to_string(),
            }
            .into();
        assert_eq!(
            to_value(&matched).unwrap(),
            json!({ "code": "MatchedProcedureDiffers", "procedure_id": "proc-1" }),
        );

        // Task unit variants must still emit their code (never null).
        for (err, code) in [
            (
                FundPaymentReconciliationTask::PaymentAlreadyImported,
                "PaymentAlreadyImported",
            ),
            (
                FundPaymentReconciliationTask::NoValidCandidatesAfterCorrections,
                "NoValidCandidatesAfterCorrections",
            ),
            (
                FundPaymentReconciliationTask::InvalidDateRange,
                "InvalidDateRange",
            ),
            (
                FundPaymentReconciliationTask::PdfPathRejected,
                "PdfPathRejected",
            ),
            (
                FundPaymentReconciliationTask::PdfExtractionFailed,
                "PdfExtractionFailed",
            ),
            (FundPaymentReconciliationTask::PdfHasNoText, "PdfHasNoText"),
            (FundPaymentReconciliationTask::PdfHasNoLine, "PdfHasNoLine"),
            (
                FundPaymentReconciliationTask::DatabaseError,
                "DatabaseError",
            ),
        ] {
            let composite: FundPaymentReconciliationError = err.into();
            assert_eq!(to_value(&composite).unwrap(), json!({ "code": code }));
        }

        // BC-wrapped variants flatten through the untagged composite.
        let fund: FundPaymentReconciliationError = FundError::FundIdEmpty.into();
        assert_eq!(to_value(&fund).unwrap(), json!({ "code": "FundIdEmpty" }));

        let patient: FundPaymentReconciliationError = PatientError::InvalidSsn.into();
        assert_eq!(to_value(&patient).unwrap(), json!({ "code": "InvalidSsn" }));

        let procedure: FundPaymentReconciliationError = ProcedureError::ProcedureNotFound {
            procedure_id: "proc-1".into(),
        }
        .into();
        assert_eq!(
            to_value(&procedure).unwrap(),
            json!({ "code": "ProcedureNotFound", "procedure_id": "proc-1" }),
        );

        // Intentional collision: the Task catch-all and each BC enum all emit
        // the same `{ "code": "DatabaseError" }` on the wire.
        let task_db: FundPaymentReconciliationError =
            FundPaymentReconciliationTask::DatabaseError.into();
        let fund_db: FundPaymentReconciliationError = FundError::DatabaseError.into();
        assert_eq!(to_value(&task_db).unwrap(), to_value(&fund_db).unwrap());
    }
}
