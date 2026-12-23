//! The recap of the draft: what the screen shows before validate.

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::use_cases::bank_statement_reconciliation::{
    bank_pdf_codec::BankStatementCreditLine,
    reconciliation::{BankStatementLine, BankStatementLineStatus},
};

/// The recap of the draft — a view of its lines (owner, 2026-11-15, #695).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct BankStatementRecap {
    /// Matched lines with at least one settlement item (not left aside).
    pub lines_taken_count: u32,
    /// Σ the full amounts of those lines, remainders included.
    pub total_amount: i64,
    /// Those lines whose items cover less than their amount, in document
    /// order.
    pub partly_paid_lines: Vec<BankStatementPartlyPaidLine>,
    /// The first day of the statement's period (ISO date), when the parse
    /// read it (BAS-020).
    pub period_start: Option<String>,
    /// The last day of the statement's period (ISO date), when the parse
    /// read it.
    pub period_end: Option<String>,
    /// `YYYY-MM` when the period covers exactly one calendar month.
    pub period_month: Option<String>,
}

/// One line of the recap with an acknowledged remainder (BAS-092).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct BankStatementPartlyPaidLine {
    pub line_id: String,
    pub credit_line: BankStatementCreditLine,
    pub fund_id: String,
    pub covered_amount: i64,
    pub remainder_amount: i64,
}

/// The recap: the matched lines with a settlement item, their full amount,
/// and those partly paid — a view of the lines, computed here so the screen
/// only renders it.
pub(super) fn build_recap(lines: &[BankStatementLine], period: Option<&str>) -> BankStatementRecap {
    // Matched with at least one settlement item: a left-aside line (BAS-123B)
    // has none, a rejected one is not matched.
    let taken: Vec<&BankStatementLine> = lines
        .iter()
        .filter(|l| {
            l.status == BankStatementLineStatus::Matched
                && (!l.assigned_group_ids.is_empty() || !l.assigned_procedure_ids.is_empty())
        })
        .collect();
    let partly_paid_lines = taken
        .iter()
        .filter(|l| l.covered_amount < l.credit_line.amount)
        // A matched line always has a fund (BAS-061), so nothing is dropped here.
        .filter_map(|l| {
            l.fund_id
                .as_ref()
                .map(|fund_id| BankStatementPartlyPaidLine {
                    line_id: l.line_id.clone(),
                    credit_line: l.credit_line.clone(),
                    fund_id: fund_id.clone(),
                    covered_amount: l.covered_amount,
                    remainder_amount: l.credit_line.amount - l.covered_amount,
                })
        })
        .collect();
    let dates = period.and_then(period_dates);
    BankStatementRecap {
        lines_taken_count: taken.len() as u32,
        total_amount: taken.iter().map(|l| l.credit_line.amount).sum(),
        partly_paid_lines,
        period_start: dates.map(|(start, _)| start.format("%Y-%m-%d").to_string()),
        period_end: dates.map(|(_, end)| end.format("%Y-%m-%d").to_string()),
        period_month: dates.and_then(|(start, end)| one_month(start, end)),
    }
}

/// The two dates of a period, compiled once rather than on every recompute.
static PERIOD_DATES: std::sync::LazyLock<Option<regex::Regex>> = std::sync::LazyLock::new(|| {
    regex::Regex::new(r"(\d{2}/\d{2}/\d{4})\D+(\d{2}/\d{2}/\d{4})").ok()
});

/// The two dates of the parser's period, `du DD/MM/YYYY au DD/MM/YYYY` (BAS-020).
fn period_dates(period: &str) -> Option<(NaiveDate, NaiveDate)> {
    let caps = PERIOD_DATES.as_ref()?.captures(period)?;
    let parse = |i: usize| NaiveDate::parse_from_str(caps.get(i)?.as_str(), "%d/%m/%Y").ok();
    Some((parse(1)?, parse(2)?))
}

/// `YYYY-MM` when `start..=end` is exactly one calendar month.
fn one_month(start: NaiveDate, end: NaiveDate) -> Option<String> {
    let first_of_next = if start.month() == 12 {
        NaiveDate::from_ymd_opt(start.year() + 1, 1, 1)?
    } else {
        NaiveDate::from_ymd_opt(start.year(), start.month() + 1, 1)?
    };
    (start.day() == 1 && end.succ_opt() == Some(first_of_next))
        .then(|| start.format("%Y-%m").to_string())
}

#[cfg(test)]
#[path = "recap_tests.rs"]
mod tests;
