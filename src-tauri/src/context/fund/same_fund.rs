//! Which recorded funds an identifier names (FPA-055): the same words, case and
//! accents ignored.

use super::Fund;
use crate::shared::domain::folded_text::fold_words;

/// Whether two identifiers name the same fund.
pub(crate) fn is_same_identifier(a: &str, b: &str) -> bool {
    fold_words(a) == fold_words(b)
}

/// The funds an identifier names. The first is the one that takes what is new
/// (FPA-057): the one spelled so, else the first in alphabetical order.
pub(crate) fn same_funds<'a>(funds: &'a [Fund], identifier: &str) -> Vec<&'a Fund> {
    let identifier = identifier.trim();
    let mut same: Vec<&Fund> = funds
        .iter()
        .filter(|fund| is_same_identifier(&fund.fund_identifier, identifier))
        .collect();
    same.sort_by_key(|fund| {
        let is_other_spelling = fund.fund_identifier != identifier;
        (is_other_spelling, fund.fund_identifier.as_str())
    });
    same
}

#[cfg(test)]
#[path = "same_fund_tests.rs"]
mod tests;
