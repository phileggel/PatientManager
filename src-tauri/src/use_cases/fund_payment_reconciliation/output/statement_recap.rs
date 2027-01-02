//! What a validation would record, shown before it: the figures the screen never adds up.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::use_cases::fund_payment_reconciliation::dto::FundPaymentGroupCandidate;

/// The payments of a statement, and what they come to.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct StatementRecap {
    pub procedure_count: u32,
    /// Thousandths of a euro
    pub total_amount: i64,
    /// One per payment to record, in the order of the PDF.
    pub payments: Vec<StatementPayment>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct StatementPayment {
    pub fund_label: String,
    #[specta(type = String)]
    pub payment_date: NaiveDate,
    pub procedure_count: u32,
    /// Total stated in the PDF (thousandths of a euro)
    pub total_amount: i64,
}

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
