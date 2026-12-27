use chrono::NaiveDate;

use super::procedure::Procedure;
use super::procedure_status::{PaymentMethod, ProcedureStatus};

impl Procedure {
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
