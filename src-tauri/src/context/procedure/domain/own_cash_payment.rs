//! A procedure paid in cash with its own payment: one cash payment that pays it alone
//! (PRO-361). The bank context holds that payment; what the procedure becomes is decided here.

use super::{ExpectedPaymentMethod, PaymentMethod, Procedure, ProcedureStatus};
use crate::context::procedure::ProcedureError;

/// What a write of the procedure does to its own cash payment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OwnCashPaymentChange {
    /// It has none, or keeps the one it has as it is.
    Kept,
    /// PRO-360, PRO-365
    Recorded,
    /// PRO-362, PRO-362A
    Corrected,
    /// PRO-364
    Removed,
}

impl Procedure {
    /// PRO-360, PRO-365 — paid in cash on its own date when it waits for a cash payment;
    /// with no amount to pay it is left as it is (PRO-360A).
    pub(crate) fn paid_in_expected_cash(
        self,
    ) -> Result<(Procedure, OwnCashPaymentChange), ProcedureError> {
        if self.payment_status != ProcedureStatus::Created || !self.is_payable_in_cash() {
            return Ok((self, OwnCashPaymentChange::Kept));
        }
        let paid_on = self.procedure_date;
        let paid = self.pay_directly(PaymentMethod::Cash, paid_on)?;
        Ok((paid, OwnCashPaymentChange::Recorded))
    }

    /// PRO-362 to PRO-364 — this procedure, paid by its own cash payment, once edited as
    /// `sent`: as a `Created` one is, its payment following its amount, and its date when
    /// it was paid on it.
    pub(super) fn edited_with_own_cash_payment(
        &self,
        sent: Procedure,
    ) -> Result<(Procedure, OwnCashPaymentChange), ProcedureError> {
        let edited = self.clone().revert_direct_payment().take_edit(sent)?;
        if !edited.is_payable_in_cash() {
            return Ok((edited, OwnCashPaymentChange::Removed));
        }
        let paid_on = self
            .confirmed_payment_date
            .filter(|paid_on| *paid_on != self.procedure_date)
            .unwrap_or(edited.procedure_date);
        let paid = edited.pay_directly(PaymentMethod::Cash, paid_on)?;
        // PRO-368 — a type, a patient or a fund corrected leaves the payment as it is.
        let is_same_payment = paid.confirmed_payment_date == self.confirmed_payment_date
            && paid.amount_paid() == self.amount_paid();
        let change = if is_same_payment {
            OwnCashPaymentChange::Kept
        } else {
            OwnCashPaymentChange::Corrected
        };
        Ok((paid, change))
    }

    fn is_payable_in_cash(&self) -> bool {
        self.expected_payment_method == ExpectedPaymentMethod::Cash && self.billed_amount > 0
    }
}

#[cfg(test)]
#[path = "own_cash_payment_tests.rs"]
mod tests;
