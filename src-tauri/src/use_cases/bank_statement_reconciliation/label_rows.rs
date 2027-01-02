//! The labels of the draft: one row per label, for the step that links them to a fund.

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::use_cases::bank_statement_reconciliation::{
    bank_pdf_codec::BankStatementCreditLine,
    reconciliation::{BankStatementLine, BankStatementLineStatus},
};

/// One label of the statement and what its lines share (#428).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct LabelRow {
    pub label: String,
    /// Number of credit lines carrying this label.
    pub line_count: u32,
    /// Σ of those lines' amounts.
    pub total_amount: i64,
    /// The fund once linked; `None` while undecided or rejected.
    pub fund_id: Option<String>,
    /// True when the label is marked not-a-fund-payment (BAS-030).
    pub is_rejected: bool,
    /// The fund suggested for an unknown label (BAS-032), applied by the user alone (BAS-036).
    pub suggested_fund_id: Option<String>,
    pub suggested_fund_name: Option<String>,
}

/// One row per distinct label, in the order the statement first shows them. A link applies
/// to every line of its label (BAS-066), so the first line speaks for the others. A line
/// already recorded is not counted (BAS-055C).
pub(super) fn label_rows(lines: &[BankStatementLine]) -> Vec<LabelRow> {
    let mut rows: Vec<LabelRow> = Vec::new();
    let new_lines = (lines.iter()).filter(|l| l.status != BankStatementLineStatus::AlreadyRecorded);
    for line in new_lines {
        let BankStatementCreditLine { label, amount, .. } = &line.credit_line;
        if let Some(row) = rows.iter_mut().find(|row| &row.label == label) {
            row.line_count += 1;
            row.total_amount += amount;
        } else {
            rows.push(LabelRow {
                label: label.clone(),
                line_count: 1,
                total_amount: *amount,
                fund_id: line.fund_id.clone(),
                is_rejected: line.status == BankStatementLineStatus::Rejected,
                suggested_fund_id: line.suggested_fund_id.clone(),
                suggested_fund_name: line.suggested_fund_name.clone(),
            });
        }
    }
    rows
}

#[cfg(test)]
#[path = "label_rows_tests.rs"]
mod tests;
