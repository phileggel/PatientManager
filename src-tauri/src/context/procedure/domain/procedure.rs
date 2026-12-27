use anyhow::Result;
use chrono::NaiveDate;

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
    written_off_on: Option<NaiveDate>,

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
        }
    }

    /// PRO-331 — what is still awaited on the procedure: billed minus paid, a
    /// missing paid amount counting 0, never negative. Derived, never stored.
    pub fn awaited_amount(&self) -> i64 {
        (self.billed_amount - self.paid_amount.unwrap_or(0)).max(0)
    }

    /// FPM-210 — what a fund payment holds for the procedure: what the fund paid, else its
    /// billed amount.
    pub fn amount_in_fund_payment(&self) -> i64 {
        self.paid_amount.unwrap_or(self.billed_amount)
    }

    /// PRO-332 — whom the awaited amount is awaited from: the procedure's fund
    /// when it has one, else its patient. Derived, never stored.
    pub fn awaited_from(&self) -> AwaitedFrom {
        match &self.fund_id {
            Some(fund_id) => AwaitedFrom::Fund {
                fund_id: fund_id.clone(),
            },
            None => AwaitedFrom::Patient,
        }
    }

    /// PRO-340 — an amount is still awaited on it, written off or not: a status
    /// PRO-330 counts as unpaid and an awaited amount above 0. What a write-off
    /// needs, and what keeps one (PRO-343).
    pub fn awaits_payment(&self) -> bool {
        self.payment_status.is_unpaid() && self.awaited_amount() > 0
    }

    /// PRO-330 — an amount is still awaited on it and it is not written off.
    pub fn is_unpaid(&self) -> bool {
        self.awaits_payment() && !self.is_written_off()
    }

    /// PRO-340 — the day its awaited amount was written off, if it was.
    pub fn written_off_on(&self) -> Option<NaiveDate> {
        self.written_off_on
    }

    /// PRO-340 — its awaited amount was written off.
    pub fn is_written_off(&self) -> bool {
        self.written_off_on.is_some()
    }

    /// PRO-340, PRO-340A — the user accepts to lose what it still awaits: its
    /// write-off dated `today`, nothing else changed. Refused when it is already
    /// written off or awaits nothing.
    pub fn write_off(mut self, today: NaiveDate) -> Result<Self, ProcedureError> {
        if self.is_written_off() {
            return Err(ProcedureError::ProcedureAlreadyWrittenOff {
                procedure_id: self.id,
            });
        }
        if !self.awaits_payment() {
            return Err(ProcedureError::ProcedureAwaitsNothing {
                procedure_id: self.id,
            });
        }
        self.written_off_on = Some(today);
        Ok(self)
    }

    /// PRO-341, PRO-341A — its write-off undone: it counts again as before.
    /// Refused when it is not written off.
    pub fn undo_write_off(mut self) -> Result<Self, ProcedureError> {
        if !self.is_written_off() {
            return Err(ProcedureError::ProcedureNotWrittenOff {
                procedure_id: self.id,
            });
        }
        self.written_off_on = None;
        Ok(self)
    }

    /// PRO-342B, PRO-343, REF-261 — a stored write-off still holds on it: it
    /// still awaits payment, or it is `Overpaid`, a refund keeping the write-off.
    pub fn keeps_write_off(&self) -> bool {
        self.awaits_payment() || self.payment_status == ProcedureStatus::Overpaid
    }

    /// PRO-342B, PRO-343, REF-261 — an edit of `stored` keeps its write-off while
    /// it still holds (`keeps_write_off`), and drops it otherwise; it never takes
    /// one of its own.
    pub(in crate::context::procedure) fn carry_write_off_of(mut self, stored: &Procedure) -> Self {
        self.written_off_on = stored.written_off_on.filter(|_| self.keeps_write_off());
        self
    }

    /// The write-off storage holds for it, on a procedure `restore` built:
    /// for the repository only, never to write off (use `write_off`).
    pub(in crate::context::procedure) fn with_stored_write_off(
        mut self,
        written_off_on: Option<NaiveDate>,
    ) -> Self {
        self.written_off_on = written_off_on;
        self
    }

    /// Sets all payment-related fields together (payment_method, confirmed_payment_date, paid_amount)
    ///
    /// Used when adding or updating payment information from reconciliation data.
    /// Ensures all 3 fields are updated consistently as a single logical operation.
    pub fn with_payment_info(
        mut self,
        payment_method: PaymentMethod,
        confirmed_payment_date: Option<NaiveDate>,
        paid_amount: Option<i64>,
    ) -> Self {
        self.payment_method = payment_method;
        self.confirmed_payment_date = confirmed_payment_date;
        self.paid_amount = paid_amount;
        self
    }

    /// Clears all payment-related fields (sets to default/None).
    ///
    /// Used when removing payment information (e.g., when a procedure
    /// is removed from a payment group, FPM-310). Sets payment_method
    /// to None and clears both stage dates and amounts.
    pub fn clear_payment_info(mut self) -> Self {
        self.payment_method = PaymentMethod::None;
        self.fund_reconciliation_date = None;
        self.confirmed_payment_date = None;
        self.paid_amount = None;
        self
    }

    /// R15 — Paid directly by the patient: `DirectlyPaid`, its method, date and
    /// billed amount set. Only a `Created` procedure is paid so (BSM-039).
    pub fn pay_directly(
        mut self,
        payment_method: PaymentMethod,
        confirmed_date: NaiveDate,
    ) -> Result<Self, ProcedureError> {
        if self.payment_status != ProcedureStatus::Created {
            return Err(ProcedureError::ProcedureStatusNotCreated {
                procedure_id: self.id,
            });
        }
        self.payment_status = ProcedureStatus::DirectlyPaid;
        let amount = self.billed_amount;
        Ok(self.with_payment_info(payment_method, Some(confirmed_date), Some(amount)))
    }

    /// R7 — Settled by the fund's wire that settles its group: `Reconciled` →
    /// `FundPaid`, `PartiallyReconciled` → `PartiallyFundPaid`, the wire's method and
    /// date set, the paid amount kept. An `Overpaid` procedure is left as it is
    /// (owner, #602), a linked refund's takes the fields and keeps its status
    /// (REF-258); any other status is refused (BSM-037A).
    pub fn settle_by_fund_group(mut self, wire_date: NaiveDate) -> Result<Self, ProcedureError> {
        if self.payment_status == ProcedureStatus::Overpaid {
            return Ok(self);
        }
        self.payment_status = match self.payment_status {
            ProcedureStatus::Reconciled => ProcedureStatus::FundPaid,
            ProcedureStatus::PartiallyReconciled => ProcedureStatus::PartiallyFundPaid,
            ProcedureStatus::OverpaymentRefund => ProcedureStatus::OverpaymentRefund,
            _ => {
                return Err(ProcedureError::ProcedureStatusNotReconciled {
                    procedure_id: self.id,
                })
            }
        };
        let amount = self.paid_amount;
        Ok(self.with_payment_info(PaymentMethod::BankTransfer, Some(wire_date), amount))
    }

    /// BSM-051, BAS-115 — Settled by a fund's wire that came with no bordereau:
    /// `FundPaid` in one step, paid by bank transfer on the wire's date for its
    /// billed amount, its fund reconciliation dated the same day. Only a
    /// `Created` procedure is settled so.
    pub fn settle_by_fund_wire(mut self, wire_date: NaiveDate) -> Result<Self, ProcedureError> {
        if self.payment_status != ProcedureStatus::Created {
            return Err(ProcedureError::ProcedureStatusNotCreated {
                procedure_id: self.id,
            });
        }
        self.payment_status = ProcedureStatus::FundPaid;
        let amount = self.billed_amount;
        Ok(self
            .with_payment_info(PaymentMethod::BankTransfer, Some(wire_date), Some(amount))
            .with_fund_reconciliation_date(Some(wire_date)))
    }

    /// R16 — Its direct payment gone: `Created` again, payment info cleared.
    pub fn revert_direct_payment(mut self) -> Self {
        self.payment_status = ProcedureStatus::Created;
        self.clear_payment_info()
    }

    /// R8 — The wire that settled its group gone: `FundPaid` → `Reconciled`,
    /// `PartiallyFundPaid` → `PartiallyReconciled`, the wire's method and date
    /// cleared, its fund reconciliation date and paid amount kept. An `Overpaid`
    /// procedure is left as it is (owner, #602), a linked refund's loses the fields
    /// and keeps its status (REF-258).
    pub fn revert_fund_payment(mut self) -> Self {
        self.payment_status = match self.payment_status {
            ProcedureStatus::Overpaid => return self,
            ProcedureStatus::FundPaid => ProcedureStatus::Reconciled,
            ProcedureStatus::PartiallyFundPaid => ProcedureStatus::PartiallyReconciled,
            other => other,
        };
        self.payment_method = PaymentMethod::None;
        self.confirmed_payment_date = None;
        self
    }

    /// State transition: set or clear the Stage 1 fund-reconciliation date on
    /// an already-loaded aggregate. Used by fund-payment-* reconciliation flows
    /// when a procedure enters (FPM-320, FPA-300) or leaves (FPM-310, FPM-400)
    /// a `FundPaymentGroup`. Not a constructor patch — `Procedure::new` /
    /// `with_id` accept `fund_reconciliation_date` as a parameter; never chain
    /// this onto a freshly-built aggregate to thread an initial value.
    pub fn with_fund_reconciliation_date(
        mut self,
        fund_reconciliation_date: Option<NaiveDate>,
    ) -> Self {
        self.fund_reconciliation_date = fund_reconciliation_date;
        self
    }

    /// Whether a paid amount can be disputed on this procedure (FPA-212): a
    /// dispute records that the fund paid less than billed, from zero to below
    /// the billed amount. The one statement of the rule.
    pub fn accepts_dispute(&self, paid_amount: i64) -> bool {
        (0..self.billed_amount).contains(&paid_amount)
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
        let date = procedure_date.trim();
        let parsed = read_iso_date(date);
        if date.is_empty() {
            reasons.push(ProcedureInvalidReason::ProcedureDateEmpty);
        } else if parsed.is_none() {
            reasons.push(ProcedureInvalidReason::ProcedureDateInvalid);
        }
        if billed_amount.is_none() {
            reasons.push(ProcedureInvalidReason::BilledAmountEmpty);
        }
        match (parsed, billed_amount) {
            (Some(date), Some(amount)) if reasons.is_empty() => Ok((date, amount)),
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

/// Domain projection: a procedure pending reconciliation, enriched with patient identity data.
pub struct UnreconciledProcedure {
    pub procedure_id: String,
    pub patient_name: Option<String>,
    pub patient_ssn: Option<String>,
    pub procedure_date: NaiveDate,
    pub fund_id: Option<String>,
    pub amount: Option<i64>,
    /// PRO-340 — its awaited amount was written off: the FPA-500 report
    /// leaves it out, FPA-161's candidates keep it (PRO-342A).
    pub written_off: bool,
}

/// Domain projection: an *open* procedure (BAS-112) — `Created`, positive
/// billed amount, in no active fund-payment-group line — enriched with the
/// patient display name for the bank-reconciliation candidate list.
#[derive(Debug, Clone)]
pub struct OpenProcedureCandidate {
    pub procedure_id: String,
    pub procedure_date: NaiveDate,
    pub billed_amount: i64,
    pub patient_name: Option<String>,
}

#[cfg_attr(test, mockall::automock)]
#[async_trait::async_trait]
pub trait ProcedureRepository: Send + Sync {
    #[allow(clippy::too_many_arguments, reason = "one argument per field")]
    async fn create_procedure(
        &self,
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
    ) -> anyhow::Result<Procedure>;

    async fn read_all_procedures(&self) -> anyhow::Result<Vec<Procedure>>;
    async fn read_procedure(&self, id: &str) -> anyhow::Result<Option<Procedure>>;
    async fn read_procedures_by_ids(&self, ids: &[String]) -> anyhow::Result<Vec<Procedure>>;
    async fn read_procedures_by_patient_id(
        &self,
        patient_id: &str,
    ) -> anyhow::Result<Vec<Procedure>>;
    async fn update_procedure(&self, procedure: Procedure) -> anyhow::Result<Procedure>;
    /// PRO-030 — false when a payment record still refers to it, or no row matched.
    async fn delete_procedure(&self, id: &str) -> anyhow::Result<bool>;

    /// FPA-010 — the `Created` procedures of the patients holding these SSNs, dated in the
    /// range, each with its patient's SSN: those a statement's lines may take.
    async fn find_procedures_by_ssns_and_date_range_with_ssn(
        &self,
        ssns: &[String],
        start_date: NaiveDate,
        end_date: NaiveDate,
    ) -> anyhow::Result<Vec<(String, Procedure)>>;

    async fn update_batch(&self, procedures: Vec<Procedure>) -> anyhow::Result<Vec<Procedure>>;
    /// The fund's `Created` procedures, the latest first, whatever holds them.
    async fn find_created_by_fund(&self, fund_id: &str) -> anyhow::Result<Vec<Procedure>>;

    /// PRO-340, PRO-341 — stores the procedure's write-off as it stands, and
    /// nothing else of it; `false` when no procedure has its id.
    async fn update_write_off(&self, procedure: &Procedure) -> anyhow::Result<bool>;

    /// PRO-344 — the written-off procedures, whatever their date, in PRO-170's
    /// order.
    async fn find_written_off(&self) -> anyhow::Result<Vec<Procedure>>;

    /// The `Created` procedures of a period in no fund payment line, whatever their billed
    /// amount, by procedure date.
    async fn find_unreconciled_by_date_range(
        &self,
        start_date: NaiveDate,
        end_date: NaiveDate,
    ) -> anyhow::Result<Vec<UnreconciledProcedure>>;

    /// The procedures of these months (YYYY-MM) that prevent their re-import: a blocking
    /// status (`ProcedureStatus::is_blocking`, EXI-160), a fund payment line, a bank entry or a
    /// procedure refund that names it (EXI-161), or a write-off (EXI-162).
    async fn find_blocking_in_months(&self, months: &[String]) -> anyhow::Result<Vec<Procedure>>;

    /// Find procedures eligible for a direct bank payment (CHECK/CREDIT_CARD/CASH).
    /// Returns procedures with status CREATED and procedure_date in [date_min, date_max].
    /// Used for the 7-day window selection (R14) and expanded search (R20).
    async fn find_created_in_date_range(
        &self,
        date_min: NaiveDate,
        date_max: NaiveDate,
    ) -> anyhow::Result<Vec<Procedure>>;

    /// Find Created procedures for a given fund with procedure_date <= date (R19).
    /// Used by the edit modal to populate the "add procedures" selector.
    async fn find_created_by_fund_before_date(
        &self,
        fund_id: &str,
        date: NaiveDate,
    ) -> anyhow::Result<Vec<Procedure>>;

    /// Find the fund's open procedures (BAS-112) with the patient display name,
    /// ordered oldest `procedure_date` first, id ascending as the tiebreak.
    async fn find_open_by_fund_with_patient(
        &self,
        fund_id: &str,
    ) -> anyhow::Result<Vec<OpenProcedureCandidate>>;
}

#[cfg(test)]
#[path = "procedure_tests.rs"]
mod tests;
