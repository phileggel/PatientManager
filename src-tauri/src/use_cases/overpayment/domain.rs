use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::context::bank::BankEntryType;
use crate::context::procedure::{PaidProcedure, ProcedureStatus};
use crate::shared::domain::iso_date::read_iso_date;

use super::error::{OverpaymentInvalidReason, OverpaymentTask};

/// REF-040 — a reason's limit, in code points.
const MAX_REASON_CHARS: usize = 255;

/// Request DTO for creating an overpayment refund (REF-050 through REF-160).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct CreateOverpaymentRequest {
    pub source_procedure_id: String,
    /// ISO date string (YYYY-MM-DD) — read per REF-045 (REF-030).
    pub refund_date: String,
    /// Domain enum name: "CreditCard", "Check", or "OutgoingWire" (REF-060).
    pub transfer_type: String,
    /// Bank account to use for the refund bank transfer (REF-070).
    pub bank_account_id: String,
    /// Optional free-text reason, max 255 chars (REF-040).
    pub reason: Option<String>,
}

/// A refund form as the use case read it (REF-045).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReadRefund {
    pub refund_date: NaiveDate,
    pub transfer_type: BankEntryType,
}

impl CreateOverpaymentRequest {
    /// REF-045 — the form read, or every refused field at once. `paid_on` is
    /// the source's `confirmed_payment_date`; `today` the local date (REF-030).
    pub fn read(
        &self,
        paid_on: Option<NaiveDate>,
        today: NaiveDate,
    ) -> Result<ReadRefund, OverpaymentTask> {
        let mut reasons = Vec::new();
        let date = self.refund_date.trim();
        let parsed = read_iso_date(date);
        if date.is_empty() {
            reasons.push(OverpaymentInvalidReason::DateMissing);
        } else {
            match parsed {
                None => reasons.push(OverpaymentInvalidReason::DateInvalid),
                Some(d) if d > today => reasons.push(OverpaymentInvalidReason::DateInFuture),
                Some(d) if paid_on.is_some_and(|paid| d < paid) => {
                    reasons.push(OverpaymentInvalidReason::DateBeforePayment)
                }
                Some(_) => {}
            }
        }
        let transfer_type = self.transfer_type.trim();
        let accepted = transfer_type_of(transfer_type);
        if transfer_type.is_empty() {
            reasons.push(OverpaymentInvalidReason::TransferTypeMissing);
        } else if accepted.is_none() {
            reasons.push(OverpaymentInvalidReason::TransferTypeRejected);
        }
        if self.bank_account_id.trim().is_empty() {
            reasons.push(OverpaymentInvalidReason::BankAccountMissing);
        }
        if self
            .reason
            .as_deref()
            .is_some_and(|r| r.chars().count() > MAX_REASON_CHARS)
        {
            reasons.push(OverpaymentInvalidReason::ReasonTooLong);
        }
        match (parsed, accepted) {
            (Some(refund_date), Some(transfer_type)) if reasons.is_empty() => Ok(ReadRefund {
                refund_date,
                transfer_type,
            }),
            _ => Err(OverpaymentTask::OverpaymentInvalid { reasons }),
        }
    }
}

/// REF-060 — the transfer types a refund accepts.
fn transfer_type_of(name: &str) -> Option<BankEntryType> {
    match name {
        "CreditCard" => Some(BankEntryType::PatientCreditCard),
        "Check" => Some(BankEntryType::PatientCheck),
        "OutgoingWire" => Some(BankEntryType::FundOutgoingWire),
        _ => None,
    }
}

/// What the refund form shows of its source before anything is recorded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct RefundSource {
    /// REF-020 — what a refund takes back, in thousandths of a euro.
    pub refund_amount: i64,
    /// REF-075 — the account of its original bank entry, when there is one.
    pub bank_account_id: Option<String>,
}

/// Request DTO for linking a negative line to the procedure it takes back (REF-250).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct LinkRefundRequest {
    pub source_procedure_id: String,
    /// The procedure of the statement's negative line.
    pub refund_procedure_id: String,
}

/// A procedure a negative line may take back, as the user chooses it.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct RefundSourceCandidate {
    pub procedure_id: String,
    pub patient_name: Option<String>,
    pub ssn: Option<String>,
    #[specta(type = String)]
    pub procedure_date: NaiveDate,
    /// REF-020, in thousandths of a euro.
    pub received_amount: i64,
    pub payment_status: ProcedureStatus,
    /// REF-252 — what it received beyond the line's amount; negative when less.
    pub gap: i64,
}

impl RefundSourceCandidate {
    /// `line_amount` is the line's own, negative.
    pub fn of(paid: PaidProcedure, line_amount: i64) -> Self {
        let received_amount = paid.procedure.received_amount();
        let gap = paid.gap_with(line_amount);
        Self {
            procedure_id: paid.procedure.id,
            patient_name: paid.patient_name,
            ssn: paid.patient_ssn,
            procedure_date: paid.procedure.procedure_date,
            received_amount,
            payment_status: paid.procedure.payment_status,
            gap,
        }
    }
}

/// REF-251, REF-252 — the sources of a negative line, each list in its order.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct RefundSourceList {
    pub exact: Vec<RefundSourceCandidate>,
    pub nearby: Vec<RefundSourceCandidate>,
}

/// A linked refund, as the windows of its source and of its line show it.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct LinkedRefund {
    pub source_procedure_id: String,
    pub source_patient_id: String,
    #[specta(type = String)]
    pub source_procedure_date: NaiveDate,
    pub source_received_amount: i64,
    /// REF-259 — the status a cancellation would give the source now.
    pub source_status_once_cancelled: ProcedureStatus,
    /// What the fund took back: the line's amount, negative.
    pub refund_amount: i64,
    /// The date of the payment that holds the line.
    #[specta(type = String)]
    pub payment_date: NaiveDate,
}

/// Request DTO for cancelling an overpayment (REF-210, REF-256).
/// The frontend always passes the source_procedure_id as identifier.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct CancelOverpaymentRequest {
    pub source_procedure_id: String,
}

/// DTO for surfacing ProcedureRefund data to the frontend.
/// Used when the OverpaymentRefund modal needs to resolve source_procedure_id (REF-200).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct ProcedureRefundInfo {
    pub id: String,
    pub source_procedure_id: String,
    pub refund_procedure_id: String,
    pub refund_date: String,
    pub reason: Option<String>,
    pub previous_payment_status: ProcedureStatus,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn form(date: &str, reason: Option<String>) -> CreateOverpaymentRequest {
        CreateOverpaymentRequest {
            source_procedure_id: "source-1".to_string(),
            refund_date: date.to_string(),
            transfer_type: "Check".to_string(),
            bank_account_id: "account-1".to_string(),
            reason,
        }
    }

    fn day(d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 6, d).expect("a real date")
    }

    #[test]
    fn ref_030_a_refund_dated_today_or_on_the_payment_day_is_read() {
        let paid_on = Some(day(10));
        for date in ["2026-06-15", "2026-06-10"] {
            assert!(form(date, None).read(paid_on, day(15)).is_ok(), "{date}");
        }
    }

    #[test]
    fn ref_045_a_date_reason_comes_with_the_other_fields_reasons() {
        let mut req = form("2026-06-16", Some("x".repeat(256)));
        req.transfer_type = "Cash".to_string();
        assert!(matches!(
            req.read(None, day(15)),
            Err(OverpaymentTask::OverpaymentInvalid { reasons }) if reasons == [
                OverpaymentInvalidReason::DateInFuture,
                OverpaymentInvalidReason::TransferTypeRejected,
                OverpaymentInvalidReason::ReasonTooLong,
            ]
        ));
    }

    #[test]
    fn ref_040_the_limit_counts_characters_not_bytes() {
        assert!(form("2026-06-15", Some("😀".repeat(255)))
            .read(None, day(15))
            .is_ok());
        assert!(matches!(
            form("2026-06-15", Some("😀".repeat(256))).read(None, day(15)),
            Err(OverpaymentTask::OverpaymentInvalid { reasons })
                if reasons == [OverpaymentInvalidReason::ReasonTooLong]
        ));
    }
}
