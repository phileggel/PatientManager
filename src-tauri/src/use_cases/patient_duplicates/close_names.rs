//! What makes two names a possible duplicate (PDU-010, PDU-017, PDU-019). Pure: no I/O.

use serde::Serialize;
use specta::Type;

use crate::shared::domain::folded_text::fold;

/// PDU-019 — why two patients form a pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Type)]
pub enum PairReason {
    SameName,
    SwappedNames,
    CloseNames,
}

/// A name in the two forms it is compared in.
pub(super) struct ComparedName {
    /// PDU-010 — surrounding spaces, case and accents ignored.
    folded: String,
    /// PDU-017 — its words, hyphens and apostrophes read as spaces, as they are written.
    words: Vec<String>,
}

impl ComparedName {
    pub(super) fn new(name: &str) -> Self {
        let folded = fold(name.trim());
        let words = folded
            .split(|c: char| c.is_whitespace() || is_joining_mark(c))
            .filter(|word| !word.is_empty())
            .map(str::to_string)
            .collect();
        Self { folded, words }
    }

    /// The order of names in a list (PDU-013).
    pub(super) fn folded(&self) -> &str {
        &self.folded
    }

    /// PDU-010, PDU-017 — the reason these two names make a pair, or none.
    pub(super) fn reason_with(&self, other: &Self) -> Option<PairReason> {
        if self.folded.is_empty() || other.folded.is_empty() {
            return None;
        }
        if self.folded == other.folded {
            return Some(PairReason::SameName);
        }
        let mine = words_missing_from(&self.words, &other.words);
        let theirs = words_missing_from(&other.words, &self.words);
        match (mine.as_slice(), theirs.as_slice()) {
            ([], []) if self.words.is_empty() => None,
            // The same words written alike: only a hyphen, an apostrophe or a space differs.
            ([], []) if self.words == other.words => Some(PairReason::CloseNames),
            ([], []) => Some(PairReason::SwappedNames),
            ([a], [b]) if is_one_mistake(a, b) => Some(PairReason::CloseNames),
            ([one], [a, b]) | ([a, b], [one]) if is_written_as_one(one, a, b) => {
                Some(PairReason::CloseNames)
            }
            _ => None,
        }
    }
}

/// A hyphen or an apostrophe, in the forms a keyboard, a workbook or a statement writes.
fn is_joining_mark(c: char) -> bool {
    matches!(
        c,
        '-' | '\u{2010}'
            ..='\u{2015}' | '\'' | '`' | '\u{00B4}' | '\u{02BC}' | '\u{2018}' | '\u{2019}'
    )
}

/// The words of a name another one does not have, each counted as often as it is written.
fn words_missing_from<'a>(words: &'a [String], other: &[String]) -> Vec<&'a str> {
    let mut left: Vec<&String> = other.iter().collect();
    words
        .iter()
        .filter(|word| match left.iter().position(|o| o == word) {
            Some(at) => {
                left.swap_remove(at);
                false
            }
            None => true,
        })
        .map(String::as_str)
        .collect()
}

fn is_written_as_one(one: &str, a: &str, b: &str) -> bool {
    let is_joined = |first: &str, second: &str| one.strip_prefix(first) == Some(second);
    is_joined(a, b) || is_joined(b, a)
}

/// One letter missing, added or replaced, or two neighbouring letters exchanged.
fn is_one_mistake(a: &str, b: &str) -> bool {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let start = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let (a, b) = (a.get(start..), b.get(start..));
    let (Some(a), Some(b)) = (a, b) else {
        return false;
    };
    let end = (a.iter().rev().zip(b.iter().rev()))
        .take_while(|(x, y)| x == y)
        .count();
    let (a, b) = (
        a.get(..a.len().saturating_sub(end)),
        b.get(..b.len().saturating_sub(end)),
    );
    match (a, b) {
        (Some([_]), Some([] | [_])) | (Some([]), Some([_])) => true,
        (Some([x1, x2]), Some([y1, y2])) => x1 == y2 && x2 == y1,
        _ => false,
    }
}

#[cfg(test)]
#[path = "close_names_tests.rs"]
mod tests;
