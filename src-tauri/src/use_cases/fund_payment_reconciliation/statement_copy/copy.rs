use std::collections::HashSet;
use std::sync::OnceLock;

use regex::Regex;

use super::super::error::StatementCopyError;
use super::super::parsing::pdf_parser::{line_parts, unread_line_indexes, LineParts};
use super::replacements::{Forbidden, Replacements};
use super::KnownData;
use crate::shared::pdf_extractor::PagedText;

/// A line of the copy, with its place in the statement, counted from 1 among the lines
/// that hold text (ASC-021).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CopyLine {
    pub(super) page: u32,
    pub(super) line: u32,
    pub(super) text: String,
    pub(super) is_masked: bool,
    pub(super) is_unread: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CopiedStatement {
    pub(super) lines: Vec<CopyLine>,
    pub(super) page_count: u32,
    /// ASC-023 — the payment lines that are not unread.
    pub(super) read_count: u32,
}

impl CopiedStatement {
    pub(super) fn unread(&self) -> impl Iterator<Item = &CopyLine> {
        self.lines.iter().filter(|line| line.is_unread)
    }
}

/// ASC-022 — thousands apart by one space, or none. No amount starts with a zero but one
/// below a euro: that zero is a fund's number.
const WELL_WRITTEN_AMOUNT: &str = r"^-?(?:0|[1-9]\d*|[1-9]\d{0,2}(?:\s\d{3})+),\d{2}$";
/// ASC-022 — in euros.
const LARGEST_AMOUNT_DIGITS: usize = 5;

/// ASC-022 — a number written before the amount may have been read as a part of it.
fn may_hide_a_number(amount: &str) -> bool {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    let is_well_written = (RE
        .get_or_init(|| Regex::new(WELL_WRITTEN_AMOUNT).ok())
        .as_ref())
    .is_some_and(|re| re.is_match(amount));
    let euros = amount.split(',').next().unwrap_or_default();
    let digits = (euros.chars()).filter(|c| c.is_numeric()).count();
    !is_well_written || digits > LARGEST_AMOUNT_DIGITS
}

fn mask(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            c if c.is_ascii_digit() => '9',
            c if c.is_alphabetic() => 'X',
            other => other,
        })
        .collect()
}

/// A line of the statement that holds text, at its place.
struct Line<'a> {
    page: u32,
    line: u32,
    text: &'a str,
    is_unread: bool,
    /// `None` when the line is masked (ASC-020, ASC-022).
    parts: Option<LineParts>,
}

fn lines_of(statement: &PagedText) -> Vec<Line<'_>> {
    let unread: HashSet<usize> = unread_line_indexes(&statement.text).into_iter().collect();
    let mut start = 0;
    let mut place = (0, 0);
    let mut lines = Vec::new();
    for (index, raw) in statement.text.split_inclusive('\n').enumerate() {
        let page = statement.page_starts.partition_point(|&page| page <= start) as u32;
        start += raw.len();
        let text = raw.trim();
        if text.is_empty() {
            continue;
        }
        place = if page == place.0 {
            (page, place.1 + 1)
        } else {
            (page, 1)
        };
        let parts = line_parts(text);
        let hides_a_number = (parts.as_ref())
            .and_then(|parts| text.get(parts.amount.clone()))
            .is_some_and(may_hide_a_number);
        lines.push(Line {
            page: place.0,
            line: place.1,
            text,
            is_unread: unread.contains(&index) || hides_a_number,
            parts: parts.filter(|_| !hides_a_number),
        });
    }
    lines
}

pub(super) fn copy_statement(
    statement: &PagedText,
    known: &KnownData,
) -> Result<CopiedStatement, StatementCopyError> {
    let lines = lines_of(statement);
    let is_payment = |line: &Line| line.parts.as_ref().is_some_and(|parts| parts.is_payment);
    if !lines.iter().any(|line| is_payment(line) || line.is_unread) {
        return Err(StatementCopyError::NothingToCopy);
    }

    // ASC-013 — the statement counts whole, the names of its masked lines too.
    let forbidden = Forbidden::of(
        (known.patient_names.iter())
            .chain(&known.ssns)
            .chain(&known.fund_identifiers)
            .chain([&statement.text])
            .map(String::as_str),
    );
    let names = (lines.iter()).filter_map(|line| line.text.get(line.parts.as_ref()?.names.clone()));
    let replacements =
        Replacements::draw(names, &forbidden).ok_or(StatementCopyError::CopyFailed)?;

    Ok(CopiedStatement {
        read_count: lines
            .iter()
            .filter(|line| is_payment(line) && !line.is_unread)
            .count() as u32,
        page_count: statement.page_starts.len() as u32,
        lines: (lines.iter())
            .map(|line| {
                let replaced = (line.parts.as_ref())
                    .and_then(|parts| replace_names(line.text, parts, &replacements));
                CopyLine {
                    page: line.page,
                    line: line.line,
                    is_masked: replaced.is_none(),
                    text: replaced.unwrap_or_else(|| mask(line.text)),
                    is_unread: line.is_unread,
                }
            })
            .collect(),
    })
}

fn replace_names(text: &str, parts: &LineParts, replacements: &Replacements) -> Option<String> {
    let before = text.get(..parts.names.start)?;
    let names = text.get(parts.names.clone())?;
    let after = text.get(parts.names.end..)?;
    Some(format!("{before}{}{after}", replacements.apply(names)))
}

#[cfg(test)]
#[path = "copy_tests.rs"]
mod tests;
