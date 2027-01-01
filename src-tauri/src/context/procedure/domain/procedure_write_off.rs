use chrono::NaiveDate;

use super::super::error::ProcedureError;
use super::procedure::Procedure;
use super::procedure_status::ProcedureStatus;

/// What a procedure still awaits, and its loss accepted by the user.
impl Procedure {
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
}
