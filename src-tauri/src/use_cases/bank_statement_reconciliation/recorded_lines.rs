//! Which transfers of the statement the account holds already (BAS-055 to BAS-055F).

use std::collections::HashMap;

use chrono::NaiveDate;

use crate::context::bank::{BankEntry, BankEntryType};
use crate::context::fund::FundPaymentGroup;
use crate::shared::import_memory::BankFundLabelMapping;
use crate::use_cases::bank_statement_reconciliation::bank_pdf_codec::BankStatementCreditLine;

/// A fund's wire the account holds, with the funds of the payments it settles.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedWire {
    pub date: NaiveDate,
    pub amount: i64,
    /// One per payment settled, so a fund can be there twice; empty when it settles none.
    pub fund_ids: Vec<String>,
}

impl RecordedWire {
    /// BAS-055 — whether the wire can be the transfer of a line of this saved fund: one that
    /// settles payments of other funds only cannot.
    fn can_be_of(&self, fund_id: &str) -> bool {
        self.fund_ids.is_empty() || self.fund_ids.iter().any(|id| id == fund_id)
    }

    /// BAS-055A — whether the wire settles payments of this fund, and of no other.
    fn is_only_of(&self, fund_id: &str) -> bool {
        !self.fund_ids.is_empty() && self.fund_ids.iter().all(|id| id == fund_id)
    }
}

/// The funds' wires of an account, from its bank entries and the pairs `(group, entry)`.
pub(super) fn wires_of(
    bank_account_id: &str,
    entries: Vec<BankEntry>,
    entry_of_group: &[(String, String)],
    groups: &[FundPaymentGroup],
) -> Vec<RecordedWire> {
    let fund_of_group: HashMap<&str, &str> = groups
        .iter()
        .map(|group| (group.id.as_str(), group.fund_id.as_str()))
        .collect();
    let mut funds_of_entry: HashMap<&str, Vec<String>> = HashMap::new();
    for (group_id, entry_id) in entry_of_group {
        if let Some(fund_id) = fund_of_group.get(group_id.as_str()) {
            let funds = funds_of_entry.entry(entry_id).or_default();
            funds.push((*fund_id).to_string());
        }
    }
    entries
        .into_iter()
        .filter(|entry| entry.transfer_type == BankEntryType::FundWire)
        .filter(|entry| entry.bank_account.id == bank_account_id)
        .map(|entry| RecordedWire {
            date: entry.transfer_date,
            amount: entry.amount,
            fund_ids: funds_of_entry.remove(entry.id.as_str()).unwrap_or_default(),
        })
        .collect()
}

/// What a line's label says before any correction (BAS-031).
#[derive(Clone, Copy, PartialEq, Eq)]
enum SavedLabel<'a> {
    Fund(&'a str),
    Unknown,
    Rejected,
}

/// The lines of a statement compared with the wires its account holds.
pub(super) struct RecordedLines {
    /// For each line in the statement's order, whether it is already recorded.
    pub flags: Vec<bool>,
    /// BAS-055F — the statement brings nothing new.
    pub already_imported: bool,
}

/// BAS-055 to BAS-055B — compare the lines with the wires, each wire standing for one line
/// only: the lines of a saved fund first, then those of an unknown label, then the lines of
/// a saved fund that several wires add up to.
pub(super) fn recorded_lines(
    lines: &[BankStatementCreditLine],
    unread_count: u32,
    mappings: &[BankFundLabelMapping],
    wires: &[RecordedWire],
) -> RecordedLines {
    let labels: Vec<SavedLabel<'_>> = lines.iter().map(|l| saved_label(l, mappings)).collect();
    let mut free: Vec<&RecordedWire> = wires.iter().collect();
    let mut flags = vec![false; lines.len()];

    for known in [true, false] {
        for ((line, label), flag) in lines.iter().zip(&labels).zip(&mut flags) {
            *flag |= match label {
                SavedLabel::Fund(fund_id) if known => take_equal(&mut free, line, Some(fund_id)),
                SavedLabel::Unknown if !known => take_equal(&mut free, line, None),
                _ => false,
            };
        }
    }
    for ((line, label), flag) in lines.iter().zip(&labels).zip(&mut flags) {
        if let (SavedLabel::Fund(fund_id), false) = (label, *flag) {
            *flag = take_sum(&mut free, line, fund_id);
        }
    }

    let nothing_new = (flags.iter().zip(&labels))
        .all(|(recorded, label)| *recorded || *label == SavedLabel::Rejected);
    RecordedLines {
        already_imported: unread_count == 0 && nothing_new && flags.contains(&true),
        flags,
    }
}

fn saved_label<'a>(
    line: &BankStatementCreditLine,
    mappings: &'a [BankFundLabelMapping],
) -> SavedLabel<'a> {
    match mappings.iter().find(|m| m.bank_label == line.label) {
        Some(mapping) => match mapping.fund_id.as_deref() {
            Some(fund_id) => SavedLabel::Fund(fund_id),
            None => SavedLabel::Rejected,
        },
        None => SavedLabel::Unknown,
    }
}

fn date_of(line: &BankStatementCreditLine) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(&line.date, "%Y-%m-%d").ok()
}

/// BAS-055 — take the wire of the line's date and amount. One known to be of the line's fund
/// goes before one that settles nothing, which another fund's line can still take.
fn take_equal(
    free: &mut Vec<&RecordedWire>,
    line: &BankStatementCreditLine,
    fund_id: Option<&str>,
) -> bool {
    let date = date_of(line);
    let position = free
        .iter()
        .enumerate()
        .filter(|(_, wire)| Some(wire.date) == date && wire.amount == line.amount)
        .filter(|(_, wire)| fund_id.is_none_or(|id| wire.can_be_of(id)))
        .min_by_key(|(_, wire)| fund_id.is_some() && wire.fund_ids.is_empty())
        .map(|(position, _)| position);
    if let Some(position) = position {
        free.remove(position);
    }
    position.is_some()
}

/// BAS-055A — take every wire left of the line's date and fund, when they add up to it.
fn take_sum(free: &mut Vec<&RecordedWire>, line: &BankStatementCreditLine, fund_id: &str) -> bool {
    let date = date_of(line);
    let is_part = |wire: &RecordedWire| Some(wire.date) == date && wire.is_only_of(fund_id);
    let parts: Vec<i64> = (free.iter())
        .filter(|wire| is_part(wire))
        .map(|wire| wire.amount)
        .collect();
    if parts.is_empty() || parts.iter().sum::<i64>() != line.amount {
        return false;
    }
    free.retain(|wire| !is_part(wire));
    true
}

#[cfg(test)]
#[path = "recorded_lines_tests.rs"]
mod tests;
