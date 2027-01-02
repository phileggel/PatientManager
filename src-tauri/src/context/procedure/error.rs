use serde::Serialize;
use specta::Type;
use thiserror::Error;

use super::domain::Procedure;

/// Errors raised by the Procedure bounded context.
///
/// Wire shape: each variant serializes as `{ "code": "<VariantName>", ... }`
/// (struct fields when present). The frontend narrows on `code` per F27.
///
/// Scope note (PR 1 of typed-error migration): the variants listed here cover
/// every error path the BC's domain + service layer can currently produce.
/// The `Procedure` aggregate's CRUD commands are not wired through this BC's
/// api.rs (they live in `use_cases/procedure_orchestration/api.rs` and become
/// wire-typed in PR 3 of the migration). The corresponding variants
/// (`ProcedureInvalid`, `Refund*`) are reachable through `Procedure::new` /
/// `Procedure::read_form` / `ProcedureRefund::new`, called from those use cases.
#[derive(Debug, Clone, Error, Serialize, Type)]
#[serde(tag = "code")]
pub enum ProcedureError {
    // --- Procedure aggregate domain invariants ---
    /// `Procedure::pay_directly`: the procedure is not `Created` (BSM-039).
    #[error("Procedure is not in Created status: {procedure_id}")]
    ProcedureStatusNotCreated { procedure_id: String },

    /// `Procedure::settle_by_fund_group`: the procedure is neither `Reconciled`
    /// nor `PartiallyReconciled` (BSM-037A).
    #[error("Procedure is not reconciled: {procedure_id}")]
    ProcedureStatusNotReconciled { procedure_id: String },

    /// `Procedure::validate` or `Procedure::read_form` refused the procedure:
    /// every reason at once, one per field (PRO-125).
    #[error("Procedure is invalid: {reasons:?}")]
    ProcedureInvalid {
        reasons: Vec<ProcedureInvalidReason>,
    },

    // --- Procedure service-layer errors ---
    /// A `Procedure` lookup by id returned no row (e.g. the delete guard in
    /// `ProcedureOrchestrationService` reading the target before deletion).
    #[error("Procedure not found: {procedure_id}")]
    ProcedureNotFound { procedure_id: String },

    /// PRO-350 — the patient has a procedure on that day already: these. The user may confirm.
    #[error("The patient already has {} procedure(s) on that day", recorded.len())]
    DayAlreadyHasProcedure { recorded: Vec<Procedure> },

    /// PRO-190 — an edit of a procedure linked to a payment changes its type only.
    #[error("Procedure is linked to a payment: only its type can be changed")]
    ProcedureEditTypeOnly,

    /// PRO-253 — an edit changes how a procedure is to be paid only while it awaits a payment.
    #[error("The expected payment method of a paid procedure cannot be changed")]
    ExpectedPaymentMethodNotEditable,

    /// PRO-030A, PRO-030B — a procedure linked to a payment is not deleted.
    #[error("Procedure is linked to a payment and cannot be deleted")]
    ProcedureDeleteBlocked,

    /// REF-200 — a refund procedure is not edited.
    #[error("A refund procedure cannot be edited")]
    RefundProcedureNotEditable,

    /// PRO-340A: a write-off of a procedure already written off.
    #[error("Procedure is already written off: {procedure_id}")]
    ProcedureAlreadyWrittenOff { procedure_id: String },

    /// PRO-340A: a write-off of a procedure whose status is not unpaid or that
    /// awaits nothing.
    #[error("Procedure awaits nothing to write off: {procedure_id}")]
    ProcedureAwaitsNothing { procedure_id: String },

    /// PRO-341A: an undo of a procedure that is not written off.
    #[error("Procedure is not written off: {procedure_id}")]
    ProcedureNotWrittenOff { procedure_id: String },

    /// PRO-333: the unpaid procedures were asked for a period whose first month
    /// comes after its last, or for a month that is not a valid `YYYY-MM` month.
    #[error("Unpaid procedures period is invalid")]
    UnpaidPeriodInvalid,

    // --- ProcedureType aggregate domain invariants ---
    /// `ProcedureType::validate_fields` rejected an empty/whitespace name.
    #[error("Procedure type name cannot be empty")]
    ProcedureTypeNameEmpty,

    /// `ProcedureType::validate_fields` rejected a negative default amount.
    #[error("Default amount cannot be negative")]
    DefaultAmountNegative,

    // --- ProcedureType service-layer errors ---
    /// `ProcedureTypeService` lookup by id returned no row.
    #[error("Procedure type not found: {procedure_type_id}")]
    ProcedureTypeNotFound { procedure_type_id: String },

    /// `ProcedureTypeService` add/update rejected because another row already
    /// uses the same name.
    #[error("A procedure type with this name already exists")]
    ProcedureTypeNameDuplicate,

    /// `ProcedureTypeService` rejected mutation of the reserved `import-pdf`
    /// procedure type.
    #[error("The reserved import-pdf type cannot be modified")]
    ReservedTypeNotMutable,

    // --- ProcedureRefund aggregate domain invariants (REF-040) ---
    /// `ProcedureRefund::validate` rejected a reason exceeding the 255-char cap.
    #[error("Refund reason must not exceed 255 characters")]
    RefundReasonTooLong,

    /// `ProcedureRefund::new` rejected a refund date that does not parse as
    /// `YYYY-MM-DD`.
    #[error("Invalid refund date format (expected YYYY-MM-DD)")]
    InvalidRefundDateFormat,

    // --- Infra catch-all ---
    /// Repository / sqlx-level failure. Underlying error is logged at the
    /// call site via `tracing::error!`; the wire surface carries no detail.
    #[error("An unexpected database error occurred")]
    DatabaseError,
}

/// Why a procedure is refused; one per invalid field (PRO-125).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
pub enum ProcedureInvalidReason {
    /// No patient, or a blank one.
    PatientIdEmpty,
    /// No procedure type, or a blank one.
    ProcedureTypeIdEmpty,
    /// No date, or a blank one.
    ProcedureDateEmpty,
    /// A date that is not a valid YYYY-MM-DD date.
    ProcedureDateInvalid,
    /// No billed amount: the form's field is empty or cannot be read (NUM-013).
    BilledAmountEmpty,
    /// PRO-257A — no date for the payment saved with the edit, or a blank one.
    PaymentDateEmpty,
    /// PRO-257A — a payment date that is not a valid YYYY-MM-DD date.
    PaymentDateInvalid,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, to_value};

    #[test]
    fn each_variant_emits_a_code() {
        assert_eq!(
            to_value(ProcedureError::ProcedureInvalid {
                reasons: vec![
                    ProcedureInvalidReason::PatientIdEmpty,
                    ProcedureInvalidReason::ProcedureDateEmpty,
                ],
            })
            .unwrap(),
            json!({ "code": "ProcedureInvalid", "reasons": ["PatientIdEmpty", "ProcedureDateEmpty"] }),
        );
        assert_eq!(
            to_value(ProcedureError::ProcedureNotFound {
                procedure_id: "proc-7".into(),
            })
            .unwrap(),
            json!({ "code": "ProcedureNotFound", "procedure_id": "proc-7" }),
        );
        for (refusal, code) in [
            (
                ProcedureError::ProcedureEditTypeOnly,
                "ProcedureEditTypeOnly",
            ),
            (
                ProcedureError::RefundProcedureNotEditable,
                "RefundProcedureNotEditable",
            ),
            (
                ProcedureError::ExpectedPaymentMethodNotEditable,
                "ExpectedPaymentMethodNotEditable",
            ),
        ] {
            let sent = to_value(refusal).expect("a serialisable error");
            assert_eq!(sent, json!({ "code": code }));
        }
        assert_eq!(
            to_value(ProcedureError::DayAlreadyHasProcedure { recorded: vec![] }).unwrap(),
            json!({ "code": "DayAlreadyHasProcedure", "recorded": [] }),
        );
        assert_eq!(
            to_value(ProcedureError::ProcedureTypeNameEmpty).unwrap(),
            json!({ "code": "ProcedureTypeNameEmpty" }),
        );
        assert_eq!(
            to_value(ProcedureError::DefaultAmountNegative).unwrap(),
            json!({ "code": "DefaultAmountNegative" }),
        );
        assert_eq!(
            to_value(ProcedureError::ProcedureTypeNotFound {
                procedure_type_id: "pt-42".into(),
            })
            .unwrap(),
            json!({ "code": "ProcedureTypeNotFound", "procedure_type_id": "pt-42" }),
        );
        assert_eq!(
            to_value(ProcedureError::ProcedureTypeNameDuplicate).unwrap(),
            json!({ "code": "ProcedureTypeNameDuplicate" }),
        );
        assert_eq!(
            to_value(ProcedureError::ReservedTypeNotMutable).unwrap(),
            json!({ "code": "ReservedTypeNotMutable" }),
        );
        assert_eq!(
            to_value(ProcedureError::RefundReasonTooLong).unwrap(),
            json!({ "code": "RefundReasonTooLong" }),
        );
        assert_eq!(
            to_value(ProcedureError::InvalidRefundDateFormat).unwrap(),
            json!({ "code": "InvalidRefundDateFormat" }),
        );
        assert_eq!(
            to_value(ProcedureError::DatabaseError).unwrap(),
            json!({ "code": "DatabaseError" }),
        );
    }
}
