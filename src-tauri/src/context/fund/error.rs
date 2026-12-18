use serde::Serialize;
use specta::Type;
use thiserror::Error;

/// Errors raised by the Fund bounded context.
///
/// Wire shape: each variant serializes as `{ "code": "<VariantName>", ... }`
/// (struct fields when present). The frontend narrows on `code` per F27.
#[derive(Debug, Clone, Error, Serialize, Type)]
#[serde(tag = "code")]
pub enum FundError {
    // --- Fund aggregate domain invariants ---
    /// `Fund::validate` refused the fund: every reason at once, so a form
    /// shows each one under its field in a single answer.
    #[error("Fund is invalid")]
    FundInvalid { reasons: Vec<FundInvalidReason> },

    // --- FundPaymentGroup aggregate domain invariants ---
    /// `FundPaymentGroup::read_form` (FPM-200, FPM-300A): every refused field
    /// of a fund payment form at once.
    #[error("Fund payment form refused: {reasons:?}")]
    FundPaymentGroupInvalid {
        reasons: Vec<FundPaymentGroupInvalidReason>,
    },

    /// `FundPaymentGroup::confirm_bank_payment`: a bank entry already settled
    /// the group, or it is locked (BSM-037).
    #[error("Bank payment already confirmed for fund payment group: {fund_payment_group_id}")]
    BankPaymentAlreadyConfirmed { fund_payment_group_id: String },

    /// `FundPaymentGroup::validate` rejected an empty fund_id.
    #[error("Fund ID cannot be empty")]
    FundIdEmpty,

    /// `FundPaymentGroup::validate` rejected a non-positive total amount.
    #[error("Total amount must be greater than 0")]
    TotalAmountNotPositive,

    /// `FundPaymentGroup::new` / `with_id` / service update path rejected
    /// a payment date that does not parse as `YYYY-MM-DD`.
    #[error("Invalid payment date format (expected YYYY-MM-DD)")]
    InvalidPaymentDateFormat,

    /// `FundPaymentGroup::ensure_deletable` (REF-240): a refund's group is
    /// removed only by cancelling the refund, never deleted directly.
    #[error("This fund payment group is part of a refund and cannot be deleted directly")]
    RefundGroupProtected,

    // --- FundPaymentLine aggregate domain invariants ---
    /// `FundPaymentLine::validate` rejected an empty fund_payment_group_id.
    #[error("Fund payment group ID cannot be empty")]
    FundPaymentGroupIdEmpty,

    /// `FundPaymentLine::validate` rejected an empty procedure_id.
    #[error("Procedure ID cannot be empty")]
    LineProcedureIdEmpty,

    // --- Service-layer lookup errors ---
    /// The fund an edit names is not stored (deleted meanwhile, or never there).
    #[error("Fund not found")]
    FundNotFound,

    /// `FundService::create_fund` / `update_fund`: another fund holds the
    /// identifier (a deleted fund's identifier can be taken again: the row is gone).
    #[error("Fund identifier already used by another fund")]
    IdentifierAlreadyUsed,

    /// `FundPaymentGroupService` update-by-id lookup returned no row.
    #[error("Fund payment group not found: {fund_payment_group_id}")]
    PaymentGroupNotFound { fund_payment_group_id: String },

    // --- Infra catch-all ---
    /// Repository / sqlx-level failure. Underlying error is logged at the
    /// call site via `tracing::error!`; the wire surface carries no detail.
    #[error("An unexpected database error occurred")]
    DatabaseError,
}

/// Why a fund is refused; one per invalid field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
pub enum FundInvalidReason {
    IdentifierEmpty,
    NameEmpty,
}

/// Why a fund payment form is refused, one per refused field (FPM-200,
/// FPM-300A); at most one of `DateMissing` / `DateInvalid`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
pub enum FundPaymentGroupInvalidReason {
    /// No fund, a blank one or an unknown one (a creation only: an edit keeps
    /// its fund).
    FundMissing,
    /// No payment date, or a blank one.
    DateMissing,
    /// A payment date that is not a valid YYYY-MM-DD date.
    DateInvalid,
    /// No procedure selected.
    NothingSelected,
    /// A procedure the group cannot hold: unknown, not `Created`, of another fund
    /// or of none, or given twice (FPM-120).
    ProcedureRefused,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, to_value};

    #[test]
    fn each_variant_emits_a_code() {
        assert_eq!(
            to_value(FundError::FundInvalid {
                reasons: vec![
                    FundInvalidReason::IdentifierEmpty,
                    FundInvalidReason::NameEmpty
                ]
            })
            .unwrap(),
            json!({ "code": "FundInvalid", "reasons": ["IdentifierEmpty", "NameEmpty"] }),
        );
        assert_eq!(
            to_value(FundError::IdentifierAlreadyUsed).unwrap(),
            json!({ "code": "IdentifierAlreadyUsed" }),
        );
        assert_eq!(
            to_value(FundError::FundNotFound).unwrap(),
            json!({ "code": "FundNotFound" }),
        );
        assert_eq!(
            to_value(FundError::FundIdEmpty).unwrap(),
            json!({ "code": "FundIdEmpty" }),
        );
        assert_eq!(
            to_value(FundError::TotalAmountNotPositive).unwrap(),
            json!({ "code": "TotalAmountNotPositive" }),
        );
        assert_eq!(
            to_value(FundError::FundPaymentGroupInvalid {
                reasons: vec![
                    FundPaymentGroupInvalidReason::FundMissing,
                    FundPaymentGroupInvalidReason::DateInvalid,
                ],
            })
            .unwrap(),
            json!({ "code": "FundPaymentGroupInvalid", "reasons": ["FundMissing", "DateInvalid"] }),
        );
        assert_eq!(
            to_value(FundError::InvalidPaymentDateFormat).unwrap(),
            json!({ "code": "InvalidPaymentDateFormat" }),
        );
        assert_eq!(
            to_value(FundError::RefundGroupProtected).unwrap(),
            json!({ "code": "RefundGroupProtected" }),
        );
        assert_eq!(
            to_value(FundError::FundPaymentGroupIdEmpty).unwrap(),
            json!({ "code": "FundPaymentGroupIdEmpty" }),
        );
        assert_eq!(
            to_value(FundError::LineProcedureIdEmpty).unwrap(),
            json!({ "code": "LineProcedureIdEmpty" }),
        );
        assert_eq!(
            to_value(FundError::PaymentGroupNotFound {
                fund_payment_group_id: "fpg-42".into(),
            })
            .unwrap(),
            json!({ "code": "PaymentGroupNotFound", "fund_payment_group_id": "fpg-42" }),
        );
        assert_eq!(
            to_value(FundError::DatabaseError).unwrap(),
            json!({ "code": "DatabaseError" }),
        );
    }
}
