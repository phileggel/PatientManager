use chrono::NaiveDate;

use super::expected_payment::ExpectedPaymentMethod;
use super::procedure_status::{PaymentMethod, ProcedureStatus};
use super::unpaid::AwaitedFrom;
use serde::{Deserialize, Serialize};
use specta::Type;
use uuid::Uuid;

use super::super::error::{ProcedureError, ProcedureInvalidReason};
use crate::shared::domain::iso_date::read_iso_date;

/// Healthcare Procedure aggregate root
///
/// Represents a healthcare procedure (service/procedure) record with foreign key references
/// to Patient, Fund, and Procedure Type.
///
/// Payment tracking:
/// - billed_amount: Total amount charged/invoiced for the procedure (thousandths of a euro)
/// - paid_amount: Amount actually paid/received from patient or fund (thousandths of a euro)
/// - confirmed_payment_date: When the payment was confirmed (from reconciliation)
/// - payment_method: How payment was made (Cash/Check/BankCard/BankTransfer/None)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Procedure {
    /// Foreign key to Patient (required)
    pub patient_id: String,
    /// Foreign key to Fund (optional - procedure can exist without a fund)
    pub fund_id: Option<String>,
    /// Foreign key to ProcedureType (required)
    pub procedure_type_id: String,
    /// Procedure date (required, ISO format: YYYY-MM-DD)
    #[specta(type = String)]
    pub procedure_date: NaiveDate,
    /// Total amount charged/invoiced for this procedure, in thousandths of a euro (e.g. 1234 = 1.234 €).
    /// Mandatory: PRO-120 requires a non-null value at the domain level. When no value is
    /// propagated from the patient's history (PRO-020) or the procedure type's
    /// `default_amount` (PRO-025), the form submits `0`.
    /// Source: Excel import column F or manual entry.
    pub billed_amount: i64,

    /// Payment method used for this procedure
    /// Determines how payment was made: Cash/Check/BankCard/BankTransfer/None
    /// - Cash: Electronic payment (ES in Excel)
    /// - Check: Check payment (CH in Excel)
    /// - BankCard: Credit/debit card (available for future use)
    /// - BankTransfer: Inferred from confirmed_payment_date during reconciliation
    /// - None: No payment information or no confirmed payment date
    pub payment_method: PaymentMethod,

    /// Procedure status in the reconciliation lifecycle
    /// Tracks progress through: None → Created → Reconciled → FundPaid (or DirectlyPaid)
    /// - None: Initial state
    /// - Created: Procedure created, awaiting reconciliation
    /// - Reconciled: Associated with a fund payment group
    /// - DirectlyPaid: Paid directly (cash/card), no fund reconciliation
    /// - FundPaid: Bank payment matched via fund reconciliation
    pub payment_status: ProcedureStatus,

    /// Stage 1 — fund-declared payment date from the fund document
    /// (ISO format: YYYY-MM-DD). Set by fund-payment-* reconciliation
    /// flows when the procedure enters a `FundPaymentGroup` (PRO-250,
    /// FPM-320, FPA-300); cleared on removal (FPM-310, FPM-400).
    /// Distinct from `confirmed_payment_date` which is Stage 2 only.
    #[specta(type = String)]
    pub fund_reconciliation_date: Option<NaiveDate>,

    /// Stage 2 — bank-side confirmed payment date (ISO format:
    /// YYYY-MM-DD). Set by bank-statement-* reconciliation flows when
    /// the procedure's group is matched to a bank transfer, or
    /// directly at Excel import (column J) for procedures arriving
    /// with payment data already present.
    /// Presence of this date triggers BankTransfer inference if
    /// payment_method not explicit.
    #[specta(type = String)]
    pub confirmed_payment_date: Option<NaiveDate>,

    /// Actual amount paid/received from patient or fund, in thousandths of a euro (e.g. 1234 = 1.234 €)
    /// May differ from billed_amount (partial payment, overpayment, etc.)
    /// Source: Excel import column K or reconciliation statement
    pub paid_amount: Option<i64>,

    /// PRO-340 — the day its awaited amount was written off, if it was. Set and
    /// cleared only by `write_off` and `undo_write_off`, and by storage, which
    /// keeps it only while it holds (PRO-343).
    #[specta(type = Option<String>)]
    pub(super) written_off_on: Option<NaiveDate>,

    /// PRO-221, PRO-253 — how it is to be paid, as the user chose it: by a fund unless
    /// `expecting` says otherwise. No payment changes it (PRO-254), a line of a fund's
    /// statement linked to it by hand aside (FPA-240C).
    pub(super) expected_payment_method: ExpectedPaymentMethod,

    /// Metadata - not a domain property
    pub id: String,
}

impl Procedure {
    /// Creates a new Procedure with validation and generates ID.
    #[allow(clippy::too_many_arguments, reason = "one argument per field")]
    pub fn new(
        patient_id: String,
        fund_id: Option<String>,
        procedure_type_id: String,
        procedure_date: NaiveDate,
        billed_amount: i64,
        payment_method: PaymentMethod,
        fund_reconciliation_date: Option<NaiveDate>,
        confirmed_payment_date: Option<NaiveDate>,
        paid_amount: Option<i64>,
        payment_status: ProcedureStatus,
    ) -> Result<Self, ProcedureError> {
        Self::validate(&patient_id, &procedure_type_id)?;

        Ok(Self {
            id: Uuid::new_v4().to_string(),
            patient_id,
            fund_id,
            procedure_type_id,
            procedure_date,
            billed_amount,
            payment_method,
            fund_reconciliation_date,
            confirmed_payment_date,
            paid_amount,
            payment_status,
            written_off_on: None,
            expected_payment_method: ExpectedPaymentMethod::Fund,
        })
    }

    /// Creates a Procedure with an existing ID and validation.
    /// Used when updating a procedure from external input (API, imports, etc.).
    /// Does NOT generate a new ID.
    #[allow(clippy::too_many_arguments, reason = "one argument per field")]
    pub fn with_id(
        id: String,
        patient_id: String,
        fund_id: Option<String>,
        procedure_type_id: String,
        procedure_date: NaiveDate,
        billed_amount: i64,
        payment_method: PaymentMethod,
        fund_reconciliation_date: Option<NaiveDate>,
        confirmed_payment_date: Option<NaiveDate>,
        paid_amount: Option<i64>,
        payment_status: ProcedureStatus,
    ) -> Result<Self, ProcedureError> {
        Self::validate(&patient_id, &procedure_type_id)?;

        Ok(Self {
            id,
            patient_id,
            fund_id,
            procedure_type_id,
            procedure_date,
            billed_amount,
            payment_method,
            fund_reconciliation_date,
            confirmed_payment_date,
            paid_amount,
            payment_status,
            written_off_on: None,
            expected_payment_method: ExpectedPaymentMethod::Fund,
        })
    }

    /// Restores a Procedure from database storage (no validation).
    /// Data from storage is already validated.
    #[allow(clippy::too_many_arguments, reason = "one argument per field")]
    pub fn restore(
        id: String,
        patient_id: String,
        fund_id: Option<String>,
        procedure_type_id: String,
        procedure_date: NaiveDate,
        billed_amount: i64,
        payment_method: PaymentMethod,
        fund_reconciliation_date: Option<NaiveDate>,
        confirmed_payment_date: Option<NaiveDate>,
        paid_amount: Option<i64>,
        payment_status: ProcedureStatus,
    ) -> Self {
        Self {
            id,
            patient_id,
            fund_id,
            procedure_type_id,
            procedure_date,
            billed_amount,
            payment_method,
            fund_reconciliation_date,
            confirmed_payment_date,
            paid_amount,
            payment_status,
            written_off_on: None,
            expected_payment_method: ExpectedPaymentMethod::Fund,
        }
    }

    /// PRO-332 — whom the awaited amount is awaited from: the procedure's fund
    /// when it has one and a fund is to pay, else its patient. Derived, never stored.
    pub fn awaited_from(&self) -> AwaitedFrom {
        match &self.fund_id {
            Some(fund_id) if self.expected_payment_method.is_fund() => AwaitedFrom::Fund {
                fund_id: fund_id.clone(),
            },
            _ => AwaitedFrom::Patient,
        }
    }

    /// What the procedure form sent, as the domain reads it (PRO-125): the
    /// date parsed and the billed amount, or every missing or malformed field at
    /// once. An amount of 0 is accepted.
    pub fn read_form(
        patient_id: &str,
        procedure_type_id: &str,
        procedure_date: &str,
        billed_amount: Option<i64>,
    ) -> Result<(NaiveDate, i64), ProcedureError> {
        let mut reasons = Self::required_reasons(patient_id, procedure_type_id);
        let parsed = read_form_date(
            procedure_date,
            &mut reasons,
            ProcedureInvalidReason::ProcedureDateEmpty,
            ProcedureInvalidReason::ProcedureDateInvalid,
        );
        if billed_amount.is_none() {
            reasons.push(ProcedureInvalidReason::BilledAmountEmpty);
        }
        match (parsed, billed_amount) {
            (Some(date), Some(amount)) if reasons.is_empty() => Ok((date, amount)),
            _ => Err(ProcedureError::ProcedureInvalid { reasons }),
        }
    }

    /// PRO-257A — the date of the payment saved with an edit, as its form sent it. `edit` is
    /// what the form of the procedure gave: the fields both refuse are given at once.
    pub fn read_payment_date<T>(
        payment_date: &str,
        edit: Result<T, ProcedureError>,
    ) -> Result<(T, NaiveDate), ProcedureError> {
        let (edit, mut reasons) = match edit {
            Ok(edit) => (Some(edit), Vec::new()),
            Err(ProcedureError::ProcedureInvalid { reasons }) => (None, reasons),
            Err(other) => return Err(other),
        };
        let parsed = read_form_date(
            payment_date,
            &mut reasons,
            ProcedureInvalidReason::PaymentDateEmpty,
            ProcedureInvalidReason::PaymentDateInvalid,
        );
        match (edit, parsed) {
            (Some(edit), Some(date)) => Ok((edit, date)),
            _ => Err(ProcedureError::ProcedureInvalid { reasons }),
        }
    }

    /// Validates the required references: every reason for a refusal, not the first one.
    fn validate(patient_id: &str, procedure_type_id: &str) -> Result<(), ProcedureError> {
        let reasons = Self::required_reasons(patient_id, procedure_type_id);
        if reasons.is_empty() {
            Ok(())
        } else {
            Err(ProcedureError::ProcedureInvalid { reasons })
        }
    }

    fn required_reasons(patient_id: &str, procedure_type_id: &str) -> Vec<ProcedureInvalidReason> {
        let mut reasons = Vec::new();
        if patient_id.trim().is_empty() {
            reasons.push(ProcedureInvalidReason::PatientIdEmpty);
        }
        if procedure_type_id.trim().is_empty() {
            reasons.push(ProcedureInvalidReason::ProcedureTypeIdEmpty);
        }
        reasons
    }
}

/// A form's date, or why it is refused, added to `reasons`.
fn read_form_date(
    sent: &str,
    reasons: &mut Vec<ProcedureInvalidReason>,
    empty: ProcedureInvalidReason,
    invalid: ProcedureInvalidReason,
) -> Option<NaiveDate> {
    let sent = sent.trim();
    let date = read_iso_date(sent);
    if sent.is_empty() {
        reasons.push(empty);
    } else if date.is_none() {
        reasons.push(invalid);
    }
    date
}

#[cfg(test)]
#[path = "procedure_tests.rs"]
mod tests;
