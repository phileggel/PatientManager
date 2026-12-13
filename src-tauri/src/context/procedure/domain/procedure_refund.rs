use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use specta::Type;
use uuid::Uuid;

use super::super::error::ProcedureError;
use super::linked_refund::PaidProcedure;
use super::procedure::Procedure;
use super::procedure_status::{PaymentMethod, ProcedureStatus};

/// Maximum length for the optional reason field (REF-040).
const MAX_REASON_LEN: usize = 255;

/// ProcedureRefund entity
///
/// Records the link between an original paid procedure and the refund procedure
/// created to offset an overpayment (REF-130). Immutable once created (REF-140).
/// Owned by `context/procedure/` (REF-150).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct ProcedureRefund {
    pub id: String,
    /// The original procedure that was overpaid.
    pub source_procedure_id: String,
    /// The negative procedure that represents the refund: created with it (REF-090),
    /// or the statement's negative line (REF-250).
    pub refund_procedure_id: String,
    /// The fund payment group created for the refund (REF-100), or the statement's
    /// own when the refund is linked (REF-250).
    pub refund_fund_payment_group_id: String,
    /// The bank transfer created for the refund (REF-110); none when it is linked:
    /// the fund took the money back itself (REF-250).
    pub refund_bank_transfer_id: Option<String>,
    /// The date the refund was recorded/paid.
    #[specta(type = String)]
    pub refund_date: NaiveDate,
    /// Optional text explaining why the refund was requested (max 255 chars, REF-040).
    pub reason: Option<String>,
    /// The source procedure's payment status before it became `Overpaid`.
    /// Used by REF-210 to revert the source to its exact prior state.
    pub previous_payment_status: ProcedureStatus,
}

impl ProcedureRefund {
    /// Creates a new ProcedureRefund with validation and generates ID.
    #[allow(clippy::too_many_arguments, reason = "one argument per field")]
    pub fn new(
        source_procedure_id: String,
        refund_procedure_id: String,
        refund_fund_payment_group_id: String,
        refund_bank_transfer_id: String,
        refund_date: String,
        reason: Option<String>,
        previous_payment_status: ProcedureStatus,
    ) -> Result<Self, ProcedureError> {
        Self::validate(&reason)?;

        let parsed_date = NaiveDate::parse_from_str(&refund_date, "%Y-%m-%d")
            .map_err(|_| ProcedureError::InvalidRefundDateFormat)?;

        Ok(Self {
            id: Uuid::new_v4().to_string(),
            source_procedure_id,
            refund_procedure_id,
            refund_fund_payment_group_id,
            refund_bank_transfer_id: Some(refund_bank_transfer_id),
            refund_date: parsed_date,
            reason,
            previous_payment_status,
        })
    }

    /// REF-253 — the record of a linked refund: the line's procedure, in its
    /// statement's group, takes the source's payment back on the group's date.
    pub fn linked(
        source: &Procedure,
        line: &Procedure,
        group_id: String,
        group_date: NaiveDate,
    ) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            source_procedure_id: source.id.clone(),
            refund_procedure_id: line.id.clone(),
            refund_fund_payment_group_id: group_id,
            refund_bank_transfer_id: None,
            refund_date: group_date,
            reason: None,
            previous_payment_status: source.payment_status,
        }
    }

    /// REF-250 — the fund took the money back itself: no bank entry.
    pub fn is_linked(&self) -> bool {
        self.refund_bank_transfer_id.is_none()
    }

    /// Restores a ProcedureRefund from database storage (no validation).
    #[allow(clippy::too_many_arguments, reason = "one argument per field")]
    pub fn restore(
        id: String,
        source_procedure_id: String,
        refund_procedure_id: String,
        refund_fund_payment_group_id: String,
        refund_bank_transfer_id: Option<String>,
        refund_date: NaiveDate,
        reason: Option<String>,
        previous_payment_status: ProcedureStatus,
    ) -> Self {
        Self {
            id,
            source_procedure_id,
            refund_procedure_id,
            refund_fund_payment_group_id,
            refund_bank_transfer_id,
            refund_date,
            reason,
            previous_payment_status,
        }
    }

    fn validate(reason: &Option<String>) -> Result<(), ProcedureError> {
        if let Some(r) = reason {
            if r.chars().count() > MAX_REASON_LEN {
                return Err(ProcedureError::RefundReasonTooLong);
            }
        }
        Ok(())
    }
}

/// What an overpayment makes of a procedure.
impl Procedure {
    /// REF-020 — what the fund has really paid: a paid source with no paid amount
    /// counts as received in full.
    pub fn received_amount(&self) -> i64 {
        self.paid_amount.unwrap_or(self.billed_amount)
    }

    /// REF-010 — a refund can be recorded: a fund paid it, something was received.
    pub fn is_refundable(&self) -> bool {
        self.payment_status.is_paid_by_fund() && self.received_amount() > 0
    }

    /// REF-090 — the refund procedure of this source: its patient, fund and type,
    /// its received amount taken back (REF-020) and paid on the refund date.
    pub fn refund(
        &self,
        refund_date: NaiveDate,
        payment_method: PaymentMethod,
    ) -> Result<Self, ProcedureError> {
        Self::new(
            self.patient_id.clone(),
            self.fund_id.clone(),
            self.procedure_type_id.clone(),
            refund_date,
            -self.received_amount(),
            payment_method,
            Some(refund_date),
            Some(refund_date),
            Some(-self.received_amount()),
            ProcedureStatus::OverpaymentRefund,
        )
    }

    /// REF-160 — the source once its refund is recorded.
    pub fn become_overpaid(mut self) -> Self {
        self.payment_status = ProcedureStatus::Overpaid;
        self
    }

    /// REF-210 — the source once its refund is cancelled: the status it had. What
    /// its wire became since is the caller's to apply (REF-259).
    pub fn undo_overpaid(mut self, refund: &ProcedureRefund) -> Self {
        self.payment_status = refund.previous_payment_status;
        self
    }

    /// REF-170 — a refund procedure takes its source's type.
    pub fn take_type_of(mut self, source: &Procedure) -> Self {
        self.procedure_type_id = source.procedure_type_id.clone();
        self
    }
}

#[cfg_attr(test, mockall::automock)]
#[async_trait::async_trait]
pub trait ProcedureRefundRepository: Send + Sync {
    /// Find a ProcedureRefund by source procedure ID (REF-210, REF-200).
    async fn find_by_source_procedure_id(
        &self,
        source_id: &str,
    ) -> anyhow::Result<Option<ProcedureRefund>>;

    /// Find a ProcedureRefund by refund procedure ID (REF-200).
    async fn find_by_refund_procedure_id(
        &self,
        refund_procedure_id: &str,
    ) -> anyhow::Result<Option<ProcedureRefund>>;

    /// EXI-164 — the refunds whose source or whose refund procedure is one of these.
    async fn find_by_procedures(&self, ids: &[String]) -> anyhow::Result<Vec<ProcedureRefund>>;

    /// REF-251, REF-252 — the procedures a fund has paid, with their patient: the
    /// given patient's whatever their date, anyone's dated from `first` to `last`.
    async fn find_paid_by_fund(
        &self,
        patient_id: Option<String>,
        first: NaiveDate,
        last: NaiveDate,
    ) -> anyhow::Result<Vec<PaidProcedure>>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_new_procedure_refund() {
        let refund = ProcedureRefund::new(
            "src-id".to_string(),
            "refund-id".to_string(),
            "group-id".to_string(),
            "transfer-id".to_string(),
            "2026-04-01".to_string(),
            Some("Test reason".to_string()),
            ProcedureStatus::FundPaid,
        )
        .unwrap();

        assert_eq!(refund.source_procedure_id, "src-id");
        assert_eq!(refund.refund_procedure_id, "refund-id");
        assert_eq!(refund.previous_payment_status, ProcedureStatus::FundPaid);
        assert!(!refund.id.is_empty());
    }

    #[test]
    fn test_reason_too_long_rejected() {
        let long_reason = "x".repeat(256);
        let result = ProcedureRefund::new(
            "src-id".to_string(),
            "refund-id".to_string(),
            "group-id".to_string(),
            "transfer-id".to_string(),
            "2026-04-01".to_string(),
            Some(long_reason),
            ProcedureStatus::FundPaid,
        );
        assert!(matches!(result, Err(ProcedureError::RefundReasonTooLong)));
    }

    /// REF-040 counts characters: 255 accented ones are longer than 255 bytes.
    #[test]
    fn ref_040_255_accented_characters_are_accepted() {
        let reason = "é".repeat(255);
        let result = ProcedureRefund::new(
            "src-id".to_string(),
            "refund-id".to_string(),
            "group-id".to_string(),
            "transfer-id".to_string(),
            "2026-04-01".to_string(),
            Some(reason),
            ProcedureStatus::FundPaid,
        );
        assert!(result.is_ok());
    }

    #[test]
    fn test_reason_exactly_255_ok() {
        let reason = "x".repeat(255);
        let result = ProcedureRefund::new(
            "src-id".to_string(),
            "refund-id".to_string(),
            "group-id".to_string(),
            "transfer-id".to_string(),
            "2026-04-01".to_string(),
            Some(reason),
            ProcedureStatus::FundPaid,
        );
        assert!(result.is_ok());
    }

    fn source() -> Procedure {
        Procedure::restore(
            "source".to_string(),
            "patient".to_string(),
            Some("fund".to_string()),
            "type".to_string(),
            NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
            56_000,
            PaymentMethod::BankTransfer,
            None,
            None,
            Some(56_000),
            ProcedureStatus::PartiallyFundPaid,
        )
    }

    #[test]
    fn ref_020_090_the_refund_procedure_takes_the_received_amount_back() {
        let date = NaiveDate::from_ymd_opt(2026, 2, 1).unwrap();

        let mut paid_in_part = source();
        paid_in_part.paid_amount = Some(30_000);

        let refund = paid_in_part.refund(date, PaymentMethod::Check).unwrap();

        assert_ne!(refund.id, "source");
        assert_eq!(refund.billed_amount, -30_000);
        assert_eq!(refund.paid_amount, Some(-30_000));
        assert_eq!(refund.procedure_date, date);
        assert_eq!(refund.confirmed_payment_date, Some(date));
        assert_eq!(refund.payment_status, ProcedureStatus::OverpaymentRefund);
    }

    #[test]
    fn ref_010_020_only_what_a_fund_paid_is_refundable() {
        for (status, paid_amount, expected) in [
            (ProcedureStatus::FundPaid, Some(56_000), true),
            (ProcedureStatus::PartiallyFundPaid, Some(30_000), true),
            (ProcedureStatus::ImportFundPaid, Some(30_000), true),
            (ProcedureStatus::ImportFundPaid, None, true),
            (ProcedureStatus::ImportFundPaid, Some(0), false),
            (ProcedureStatus::Reconciled, Some(56_000), false),
            (ProcedureStatus::ImportDirectlyPaid, Some(56_000), false),
            (ProcedureStatus::Overpaid, Some(56_000), false),
        ] {
            let mut procedure = source();
            procedure.payment_status = status;
            procedure.paid_amount = paid_amount;

            assert_eq!(
                procedure.is_refundable(),
                expected,
                "{status:?}, {paid_amount:?}"
            );
        }
    }

    #[test]
    fn ref_160_210_a_cancelled_refund_gives_the_source_its_status_back() {
        let refund = ProcedureRefund::new(
            "source".to_string(),
            "refund".to_string(),
            "group".to_string(),
            "entry".to_string(),
            "2026-02-01".to_string(),
            None,
            ProcedureStatus::PartiallyFundPaid,
        )
        .unwrap();

        let overpaid = source().become_overpaid();
        assert_eq!(overpaid.payment_status, ProcedureStatus::Overpaid);

        let reverted = overpaid.undo_overpaid(&refund);
        assert_eq!(reverted, source());
    }

    #[test]
    fn ref_170_a_refund_procedure_takes_only_the_type_of_its_source() {
        let mut retyped = source();
        retyped.procedure_type_id = "other-type".to_string();
        let date = NaiveDate::from_ymd_opt(2026, 2, 1).unwrap();
        let refund = source().refund(date, PaymentMethod::Check).unwrap();

        let followed = refund.clone().take_type_of(&retyped);

        assert_eq!(followed.procedure_type_id, "other-type");
        assert_eq!(followed.billed_amount, refund.billed_amount);
        assert_eq!(followed.payment_status, refund.payment_status);
    }
}
