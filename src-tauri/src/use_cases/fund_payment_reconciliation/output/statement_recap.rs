//! What a validation would record, shown before it: the figures the screen never adds up.

use crate::use_cases::fund_payment_reconciliation::dto::{
    FundPaymentGroupCandidate, StatementPayment, StatementRecap,
};

impl StatementRecap {
    pub(in crate::use_cases::fund_payment_reconciliation) fn of(
        candidates: &[FundPaymentGroupCandidate],
    ) -> Self {
        let payments: Vec<StatementPayment> = (candidates.iter())
            .map(|candidate| StatementPayment {
                fund_label: candidate.fund_label.clone(),
                payment_date: candidate.payment_date,
                procedure_count: candidate.procedure_ids().count() as u32,
                total_amount: candidate.total_amount,
            })
            .collect();
        Self {
            procedure_count: payments.iter().map(|p| p.procedure_count).sum(),
            total_amount: payments.iter().map(|p| p.total_amount).sum(),
            payments,
        }
    }
}
