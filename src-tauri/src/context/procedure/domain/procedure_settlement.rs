use chrono::NaiveDate;

use super::super::error::ProcedureError;
use super::procedure::Procedure;
use super::procedure_status::{PaymentMethod, ProcedureStatus};

impl Procedure {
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

    /// What was paid for it so far: nothing until a payment gives an amount.
    pub fn amount_paid(&self) -> i64 {
        self.paid_amount.unwrap_or(0)
    }

    /// FPA-304 — Whether an amount pays all that was billed: a lower one is to be corrected
    /// or disputed.
    pub fn is_paid_in_full_by(&self, amount: i64) -> bool {
        amount >= self.billed_amount
    }

    /// FPM-320, FPA-300 — Taken by a payment its fund announced: `Reconciled` on the
    /// payment's date for its billed amount; a disputed one keeps its status and its paid
    /// amount. A payment date an import gave is cleared: the money is not received yet.
    pub fn reconcile_with_fund_payment(mut self, payment_date: NaiveDate) -> Self {
        if self.payment_status != ProcedureStatus::PartiallyReconciled {
            self.payment_status = ProcedureStatus::Reconciled;
            self.paid_amount = Some(self.billed_amount);
        }
        self.confirmed_payment_date = None;
        self.with_fund_reconciliation_date(Some(payment_date))
    }

    /// BAS-071 — Settled by a bank statement's line that settles its group: paid by
    /// bank transfer on the line's date, for its billed amount, or for what was
    /// reconciled when that was a part. An `Overpaid` procedure is left as it is, a
    /// linked refund's keeps its status (REF-258).
    ///
    /// BAS-115 — A procedure of a group born from the line went through no earlier
    /// fund reconciliation: it is dated the same day. The others keep their date.
    pub fn settle_by_statement(mut self, line_date: NaiveDate) -> Self {
        let paid_amount = match self.payment_status {
            ProcedureStatus::Overpaid => return self,
            ProcedureStatus::PartiallyReconciled => {
                self.payment_status = ProcedureStatus::PartiallyFundPaid;
                self.paid_amount
            }
            ProcedureStatus::OverpaymentRefund => Some(self.billed_amount),
            _ => {
                self.payment_status = ProcedureStatus::FundPaid;
                Some(self.billed_amount)
            }
        };
        let reconciled_on = self.fund_reconciliation_date.or(Some(line_date));
        self.with_payment_info(PaymentMethod::BankTransfer, Some(line_date), paid_amount)
            .with_fund_reconciliation_date(reconciled_on)
    }
}

#[cfg(test)]
#[path = "procedure_settlement_tests.rs"]
mod tests;
