//! The direct payment written with its procedure: its own cash payment (PRO-360 to PRO-368),
//! found, then recorded, corrected or removed; or the one an edit is saved with (PRO-257).

use std::collections::HashSet;

use crate::context::bank::{BankEntry, BankEntryType, BankError};
use crate::context::procedure::{
    ExpectedPaymentMethod, OwnCashPaymentChange, PaymentMethod, Procedure,
};
use crate::shared::logger::BACKEND;

use super::error::{ProcedureOrchestrationError, ProcedureOrchestrationTask};
use super::service::ProcedureOrchestrationService;
use super::uow::ProcedureTrackingUnitOfWork;

/// What a write does to the payment of its procedure, decided before it.
pub(super) enum PaymentWrite {
    Insert(BankEntry),
    Update(BankEntry),
    /// The payment's id.
    Delete(String),
}

impl PaymentWrite {
    /// On the unit of work that writes the procedure. A deletion comes before the
    /// procedure's own, an insertion after it: the payment names the procedure.
    pub(super) async fn apply(
        &self,
        uow: &mut dyn ProcedureTrackingUnitOfWork,
        procedure_id: &str,
    ) -> anyhow::Result<()> {
        match self {
            PaymentWrite::Insert(payment) => uow.insert_payment(payment, procedure_id).await,
            PaymentWrite::Update(payment) => uow.update_payment(payment).await,
            PaymentWrite::Delete(payment_id) => uow.delete_payment(payment_id).await,
        }
    }
}

/// PRO-257A — what pays a procedure saved with its payment: a check or a card.
pub(super) fn payment_of_edit(
    expected: ExpectedPaymentMethod,
) -> Result<(PaymentMethod, BankEntryType), ProcedureOrchestrationTask> {
    match expected {
        ExpectedPaymentMethod::Check => Ok((PaymentMethod::Check, BankEntryType::PatientCheck)),
        ExpectedPaymentMethod::BankCard => {
            Ok((PaymentMethod::BankCard, BankEntryType::PatientCreditCard))
        }
        ExpectedPaymentMethod::Fund | ExpectedPaymentMethod::Cash => {
            Err(ProcedureOrchestrationTask::PaymentMethodNotRecordable)
        }
    }
}

/// The bank context refuses nothing the user typed here: its errors are faults.
fn bank_failed<E: std::fmt::Debug>(
    what: &'static str,
) -> impl FnOnce(E) -> ProcedureOrchestrationError {
    move |e| {
        tracing::error!(target: BACKEND, err = ?e, what, "The direct payment of a procedure failed");
        ProcedureOrchestrationTask::DatabaseError.into()
    }
}

impl ProcedureOrchestrationService {
    /// PRO-361 — the procedures a cash payment pays alone.
    pub(super) async fn paid_by_own_cash(
        &self,
    ) -> Result<HashSet<String>, ProcedureOrchestrationError> {
        let payments = self
            .bank_links
            .find_own_cash_payments(None)
            .await
            .map_err(bank_failed("read all"))?;
        Ok(payments
            .into_iter()
            .map(|(procedure, _)| procedure)
            .collect())
    }

    /// PRO-361 — the id of the cash payment that pays this procedure alone, if any.
    pub(super) async fn own_cash_payment_id(
        &self,
        procedure_id: &str,
    ) -> Result<Option<String>, ProcedureOrchestrationError> {
        let mut payments = self
            .bank_links
            .find_own_cash_payments(Some(procedure_id))
            .await
            .map_err(bank_failed("read one"))?;
        Ok(payments.pop().map(|(_, payment_id)| payment_id))
    }

    /// The payment write that goes with `procedure`, as it is to be stored. `payment_id` is
    /// its own cash payment's, when it has one.
    pub(super) async fn plan_payment(
        &self,
        change: OwnCashPaymentChange,
        procedure: &Procedure,
        payment_id: Option<String>,
    ) -> Result<Option<PaymentWrite>, ProcedureOrchestrationError> {
        let prepare = || self.prepare_payment(procedure, BankEntryType::PatientCash);
        Ok(match (change, payment_id) {
            (OwnCashPaymentChange::Recorded, _) => {
                let payment = prepare().await.map_err(bank_failed("prepare"))?;
                Some(PaymentWrite::Insert(payment))
            }
            (OwnCashPaymentChange::Corrected, Some(id)) => {
                let payment = prepare().await.map_err(bank_failed("prepare"))?;
                let corrected = BankEntry::with_id(
                    id,
                    payment.transfer_date.to_string(),
                    payment.amount,
                    payment.transfer_type,
                    payment.bank_account,
                );
                Some(PaymentWrite::Update(
                    corrected.map_err(bank_failed("correct"))?,
                ))
            }
            (OwnCashPaymentChange::Removed, Some(id)) => Some(PaymentWrite::Delete(id)),
            _ => None,
        })
    }

    /// PRO-257 — the payment an edit is saved with, of the procedure as it is then paid.
    pub(super) async fn plan_payment_of_edit(
        &self,
        paid: &Procedure,
        entry_type: BankEntryType,
    ) -> Result<PaymentWrite, ProcedureOrchestrationError> {
        match self.prepare_payment(paid, entry_type).await {
            Ok(payment) => Ok(PaymentWrite::Insert(payment)),
            Err(BankError::AmountNotPositive) => {
                Err(ProcedureOrchestrationTask::PaymentAmountNotPositive.into())
            }
            Err(e) => Err(bank_failed("prepare")(e)),
        }
    }

    /// The bank entry that pays `paid` alone. BSM-026 — no account is asked: a direct
    /// payment has its own.
    async fn prepare_payment(
        &self,
        paid: &Procedure,
        entry_type: BankEntryType,
    ) -> Result<BankEntry, BankError> {
        let paid_on = paid.confirmed_payment_date.map(|day| day.to_string());
        self.bank_entries
            .prepare_transfer(
                paid_on.unwrap_or_default(),
                paid.amount_paid(),
                entry_type,
                String::new(),
            )
            .await
    }

    /// PRO-368 — once, when the write held a payment.
    pub(super) fn notify_payment(&self, payment: bool) {
        if payment {
            self.bank_entries.notify_transfers_updated();
        }
    }
}
