//! The payment method and the status of a procedure.

use std::str::FromStr;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use specta::Type;

/// Payment method for a healthcare procedure
///
/// Represents how a procedure payment was made, inferred from Excel import data:
/// - None: No payment information or no confirmed payment date (default)
/// - Cash: Electronic payment (ES code in Excel)
/// - Check: Check payment (CH code in Excel)
/// - BankCard: Credit/debit card payment (not currently in Excel imports, handled later)
/// - BankTransfer: Bank transfer (inferred when confirmed_payment_date exists but no explicit method)
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PaymentMethod {
    #[default]
    None,
    Cash,
    Check,
    BankCard,
    BankTransfer,
}

impl PaymentMethod {
    /// The method of a payment given by its code in the workbook (`ES`, `CH`) and the
    /// date it was confirmed: none without a date, a bank transfer for any other code.
    pub(crate) fn from_payment(
        code: Option<&str>,
        confirmed_payment_date: Option<NaiveDate>,
    ) -> Self {
        if confirmed_payment_date.is_none() {
            return PaymentMethod::None;
        }
        match code {
            Some("ES") => PaymentMethod::Cash,
            Some("CH") => PaymentMethod::Check,
            _ => PaymentMethod::BankTransfer,
        }
    }

    /// SQLite-stored representation. `None` is encoded as SQL NULL
    /// (caller decides via `Option`).
    pub fn as_db_str(self) -> Option<&'static str> {
        match self {
            PaymentMethod::None => None,
            PaymentMethod::Cash => Some("CASH"),
            PaymentMethod::Check => Some("CHECK"),
            PaymentMethod::BankCard => Some("BANK_CARD"),
            PaymentMethod::BankTransfer => Some("BANK_TRANSFER"),
        }
    }
}

impl FromStr for PaymentMethod {
    type Err = String;
    fn from_str(s: &str) -> std::result::Result<Self, Self::Err> {
        match s {
            "CASH" => Ok(PaymentMethod::Cash),
            "CHECK" => Ok(PaymentMethod::Check),
            "BANK_CARD" => Ok(PaymentMethod::BankCard),
            "BANK_TRANSFER" => Ok(PaymentMethod::BankTransfer),
            _ => Err(s.to_string()),
        }
    }
}

/// Procedure status lifecycle
///
/// Represents the reconciliation state of a healthcare procedure:
/// - None: Initial state, no reconciliation activity
/// - Created: Procedure has been created and is awaiting payment/reconciliation
/// - Reconciled: A fund payment group has been associated with this procedure
/// - DirectlyPaid: Procedure was paid directly (cash/card) without fund reconciliation (blocking re-import)
/// - FundPaid: A bank payment has been matched/reconciled with this procedure via fund (blocking re-import)
/// - ImportDirectlyPaid: From Excel import — paid directly (ES/CH), non-blocking re-import
/// - ImportFundPaid: From Excel import — fund present, method not ES/CH (non-blocking re-import)
/// - Overpaid: Source procedure whose full overpayment has been recorded (REF-160). Blocks deletion (REF-220).
/// - OverpaymentRefund: Mirror negative procedure created to offset an overpayment (REF-090). Blocks deletion (REF-230).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ProcedureStatus {
    #[default]
    None,
    Created,
    Reconciled,
    /// Fund reconciliation done but amount disputed: paid_amount ≠ billed_amount
    PartiallyReconciled,
    DirectlyPaid,
    FundPaid,
    /// Bank transfer confirmed for a partially reconciled procedure
    PartiallyFundPaid,
    ImportDirectlyPaid,
    ImportFundPaid,
    /// Source procedure whose full overpayment has been recorded (REF-160)
    Overpaid,
    /// Mirror negative procedure created to offset an overpayment (REF-090)
    OverpaymentRefund,
}

impl ProcedureStatus {
    /// Every status. A question about a group of them is answered by filtering this
    /// list with a predicate below, never by a list written at the call site (B45).
    pub const ALL: [ProcedureStatus; 11] = [
        ProcedureStatus::None,
        ProcedureStatus::Created,
        ProcedureStatus::Reconciled,
        ProcedureStatus::PartiallyReconciled,
        ProcedureStatus::DirectlyPaid,
        ProcedureStatus::FundPaid,
        ProcedureStatus::PartiallyFundPaid,
        ProcedureStatus::ImportDirectlyPaid,
        ProcedureStatus::ImportFundPaid,
        ProcedureStatus::Overpaid,
        ProcedureStatus::OverpaymentRefund,
    ];

    /// The status of a new procedure, from its payment: `Created` until it is paid,
    /// then paid directly (cash, check, or no fund) or by the fund. The two paid
    /// statuses are the import's own, which do not block a new import.
    pub(crate) fn from_payment(
        billed_amount: i64,
        paid_amount: Option<i64>,
        confirmed_payment_date: Option<NaiveDate>,
        payment_code: Option<&str>,
        fund_id: Option<&str>,
    ) -> Self {
        let is_paid = (confirmed_payment_date.is_some() && paid_amount.unwrap_or(0) > 0)
            || is_fully_paid(billed_amount, paid_amount);
        if !is_paid {
            return ProcedureStatus::Created;
        }
        let is_direct = matches!(payment_code, Some("ES") | Some("CH"));
        if is_direct || fund_id.is_none() {
            ProcedureStatus::ImportDirectlyPaid
        } else {
            ProcedureStatus::ImportFundPaid
        }
    }

    /// The statuses `is_blocking` accepts, for a query that must name them.
    pub fn blocking() -> impl Iterator<Item = ProcedureStatus> {
        Self::ALL.into_iter().filter(|status| status.is_blocking())
    }

    /// The statuses `is_paid_by_fund` accepts, for a query that must name them.
    pub fn paid_by_fund() -> impl Iterator<Item = ProcedureStatus> {
        Self::ALL
            .into_iter()
            .filter(|status| status.is_paid_by_fund())
    }

    /// True for a status that an automatic fund match may still pick up (FPA-010):
    /// the non-final ones. No wildcard arm, so a new status must be decided here.
    pub fn is_fund_match_candidate(self) -> bool {
        match self {
            ProcedureStatus::None
            | ProcedureStatus::Created
            | ProcedureStatus::Reconciled
            | ProcedureStatus::PartiallyReconciled => true,
            ProcedureStatus::DirectlyPaid
            | ProcedureStatus::FundPaid
            | ProcedureStatus::PartiallyFundPaid
            | ProcedureStatus::ImportDirectlyPaid
            | ProcedureStatus::ImportFundPaid
            | ProcedureStatus::Overpaid
            | ProcedureStatus::OverpaymentRefund => false,
        }
    }

    /// PRO-330 — a status on which an amount may still be awaited.
    ///
    /// NOTE: must stay in sync with `UNPAID_STATUSES` in the frontend
    /// (`src/features/procedure/model/procedure-row.types.ts`).
    pub fn is_unpaid(self) -> bool {
        matches!(
            self,
            ProcedureStatus::None
                | ProcedureStatus::Created
                | ProcedureStatus::PartiallyReconciled
                | ProcedureStatus::PartiallyFundPaid
                | ProcedureStatus::ImportFundPaid
                | ProcedureStatus::ImportDirectlyPaid
        )
    }

    /// REF-010 — a fund has paid it, in full or in part, the import saying so or
    /// its wire.
    pub fn is_paid_by_fund(self) -> bool {
        matches!(
            self,
            ProcedureStatus::FundPaid
                | ProcedureStatus::PartiallyFundPaid
                | ProcedureStatus::ImportFundPaid
        )
    }

    /// PRO-310 — a fund's payment covers it, in full or in part: what sets the
    /// reconciliation high-water mark. A direct payment and a refund do not.
    pub(crate) fn is_fund_reconciled(self) -> bool {
        matches!(
            self,
            ProcedureStatus::Reconciled
                | ProcedureStatus::PartiallyReconciled
                | ProcedureStatus::FundPaid
                | ProcedureStatus::PartiallyFundPaid
                | ProcedureStatus::ImportFundPaid
        )
    }

    /// PRO-060 — paid in full: with no paid amount recorded, the billed one was received.
    pub(crate) fn is_paid_in_full(self) -> bool {
        matches!(
            self,
            ProcedureStatus::Reconciled
                | ProcedureStatus::FundPaid
                | ProcedureStatus::DirectlyPaid
                | ProcedureStatus::ImportDirectlyPaid
                | ProcedureStatus::ImportFundPaid
        )
    }

    /// REF-257 — overpaid, or a refund: that refund is cancelled before its group
    /// changes.
    pub fn holds_its_group(self) -> bool {
        matches!(
            self,
            ProcedureStatus::Overpaid | ProcedureStatus::OverpaymentRefund
        )
    }

    /// True for statuses that block deletion and restrict editing
    /// (R5, R26, REF-220, REF-230).
    ///
    /// NOTE: must stay in sync with `isBlockingStatus` in the frontend
    /// (`src/features/procedure/model/procedure-row.types.ts`).
    pub fn is_blocking(self) -> bool {
        matches!(
            self,
            ProcedureStatus::Reconciled
                | ProcedureStatus::PartiallyReconciled
                | ProcedureStatus::FundPaid
                | ProcedureStatus::PartiallyFundPaid
                | ProcedureStatus::DirectlyPaid
                | ProcedureStatus::Overpaid
                | ProcedureStatus::OverpaymentRefund
        )
    }

    /// SQLite-stored representation (legacy column values, e.g.
    /// `Reconciled` → `"RECONCILIATED"`).
    pub fn as_db_str(self) -> &'static str {
        match self {
            ProcedureStatus::None => "NONE",
            ProcedureStatus::Created => "CREATED",
            ProcedureStatus::Reconciled => "RECONCILIATED",
            ProcedureStatus::PartiallyReconciled => "PARTIALLY_RECONCILED",
            ProcedureStatus::DirectlyPaid => "DIRECTLY_PAYED",
            ProcedureStatus::FundPaid => "FUND_PAYED",
            ProcedureStatus::PartiallyFundPaid => "PARTIALLY_FUND_PAYED",
            ProcedureStatus::ImportDirectlyPaid => "IMPORT_DIRECTLY_PAYED",
            ProcedureStatus::ImportFundPaid => "IMPORT_FUND_PAYED",
            ProcedureStatus::Overpaid => "OVERPAID",
            ProcedureStatus::OverpaymentRefund => "OVERPAYMENT_REFUND",
        }
    }
}

/// The whole amount is paid. An amount of `0` means none is expected: such a
/// procedure is never paid, whatever was received.
fn is_fully_paid(billed_amount: i64, paid_amount: Option<i64>) -> bool {
    billed_amount > 0 && paid_amount.is_some_and(|paid| paid >= billed_amount)
}

impl FromStr for ProcedureStatus {
    type Err = String;
    fn from_str(s: &str) -> std::result::Result<Self, Self::Err> {
        match s {
            "NONE" => Ok(ProcedureStatus::None),
            "CREATED" => Ok(ProcedureStatus::Created),
            "RECONCILIATED" => Ok(ProcedureStatus::Reconciled),
            "PARTIALLY_RECONCILED" => Ok(ProcedureStatus::PartiallyReconciled),
            "DIRECTLY_PAYED" => Ok(ProcedureStatus::DirectlyPaid),
            "FUND_PAYED" => Ok(ProcedureStatus::FundPaid),
            "PARTIALLY_FUND_PAYED" => Ok(ProcedureStatus::PartiallyFundPaid),
            "IMPORT_DIRECTLY_PAYED" => Ok(ProcedureStatus::ImportDirectlyPaid),
            "IMPORT_FUND_PAYED" => Ok(ProcedureStatus::ImportFundPaid),
            "OVERPAID" => Ok(ProcedureStatus::Overpaid),
            "OVERPAYMENT_REFUND" => Ok(ProcedureStatus::OverpaymentRefund),
            _ => Err(s.to_string()),
        }
    }
}

#[cfg(test)]
#[path = "procedure_status_tests.rs"]
mod tests;
