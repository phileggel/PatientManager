//! What an edit from the form may change on a recorded procedure.

use super::{Procedure, ProcedureStatus};
use crate::context::procedure::ProcedureError;

impl Procedure {
    /// This recorded procedure once edited as `sent`. Its status and its payment stay as
    /// recorded, whatever `sent` gives for them (PRO-250), its write-off while it holds
    /// (PRO-342B, PRO-343). Refused on a refund (REF-200), and on a procedure linked to a
    /// payment for anything but its type (PRO-190); its expected payment method changes only
    /// while it may (PRO-253).
    pub(crate) fn edited_as(&self, sent: Procedure) -> Result<Procedure, ProcedureError> {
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

    /// PRO-030A — a procedure its status links to a payment is not deleted.
    pub(crate) fn ensure_deletable(&self) -> Result<(), ProcedureError> {
        if self.payment_status.is_blocking() {
            return Err(ProcedureError::ProcedureDeleteBlocked);
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "procedure_edit_tests.rs"]
mod tests;
