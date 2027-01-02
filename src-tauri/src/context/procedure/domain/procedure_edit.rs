//! What an edit from the form may change on a recorded procedure.

use super::{ExpectedPaymentMethod, OwnCashPaymentChange, Procedure, ProcedureStatus};
use crate::context::procedure::ProcedureError;

/// A recorded procedure once edited, and what the edit does to its own cash payment.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct EditedProcedure {
    pub procedure: Procedure,
    pub cash_payment: OwnCashPaymentChange,
    /// PRO-255 — the edit changes nothing: nothing is to be written.
    pub is_unchanged: bool,
}

impl Procedure {
    /// This recorded procedure once edited as `sent`. One paid by its own cash payment is
    /// edited as a `Created` one (PRO-362), and one that then waits for cash is paid
    /// (PRO-365), even by an edit that changes nothing else.
    pub(crate) fn edited_as(
        &self,
        sent: Procedure,
        is_paid_by_own_cash: bool,
    ) -> Result<EditedProcedure, ProcedureError> {
        if is_paid_by_own_cash {
            let (procedure, cash_payment) = self.edited_with_own_cash_payment(sent)?;
            // PRO-363 — compared with cash, whatever method was expected before.
            let recorded = self.clone().expecting(ExpectedPaymentMethod::Cash);
            return Ok(EditedProcedure {
                is_unchanged: recorded == procedure,
                procedure,
                cash_payment,
            });
        }
        let (procedure, cash_payment) = self.take_edit(sent)?.paid_in_expected_cash()?;
        let procedure = procedure.carry_write_off_of(self);
        Ok(EditedProcedure {
            is_unchanged: *self == procedure,
            procedure,
            cash_payment,
        })
    }

    /// The fields of `sent` on this procedure. Its status and its payment stay as
    /// recorded, whatever `sent` gives for them (PRO-250), its write-off while it holds
    /// (PRO-342B, PRO-343). Refused on a refund (REF-200), and on a procedure linked to a
    /// payment for anything but its type (PRO-190); its expected payment method changes only
    /// while it may (PRO-253).
    pub(super) fn take_edit(&self, sent: Procedure) -> Result<Procedure, ProcedureError> {
        if self.payment_status == ProcedureStatus::OverpaymentRefund {
            return Err(ProcedureError::RefundProcedureNotEditable);
        }
        let only_type_changes = sent.patient_id == self.patient_id
            && sent.fund_id == self.fund_id
            && sent.procedure_date == self.procedure_date
            && sent.billed_amount == self.billed_amount
            && sent.expected_payment_method == self.expected_payment_method;
        if self.payment_status.is_blocking() && !only_type_changes {
            return Err(ProcedureError::ProcedureEditTypeOnly);
        }
        if sent.expected_payment_method != self.expected_payment_method
            && !self.can_change_expected_payment_method()
        {
            return Err(ProcedureError::ExpectedPaymentMethodNotEditable);
        }
        let mut edited = sent;
        edited.payment_status = self.payment_status;
        edited.payment_method = self.payment_method;
        edited.fund_reconciliation_date = self.fund_reconciliation_date;
        edited.confirmed_payment_date = self.confirmed_payment_date;
        edited.paid_amount = self.paid_amount;
        Ok(edited.carry_write_off_of(self))
    }

    /// PRO-030A — a procedure its status links to a payment is not deleted, one paid by its
    /// own cash payment aside: that payment goes with it (PRO-366).
    pub(crate) fn ensure_deletable(&self, is_paid_by_own_cash: bool) -> Result<(), ProcedureError> {
        if self.payment_status.is_blocking() && !is_paid_by_own_cash {
            return Err(ProcedureError::ProcedureDeleteBlocked);
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "procedure_edit_tests.rs"]
mod tests;
