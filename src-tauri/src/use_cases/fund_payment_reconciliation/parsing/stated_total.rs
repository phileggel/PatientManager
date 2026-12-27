//! Tells the amount of a total line from the number that ends its fund's name (FPA-036,
//! FPA-037): the line writes both in a row, with no mark between them.

use super::line_names::{gives_fund_number, words_after_fund};

/// What a total line writes after `par`, its amount not yet told from the fund's name.
pub(super) struct StatedTotal {
    /// The fund's name, without the numbers of `run`.
    name: String,
    /// The fund's number between brackets, if any.
    number: Option<String>,
    is_negative: bool,
    /// The groups of digits before the comma, an empty one where two spaces follow.
    groups: Vec<String>,
    cents: String,
}

impl StatedTotal {
    /// `None` when no reading of `run`, the numbers up to the end of the amount, is one.
    pub(super) fn new(name: &str, number: Option<&str>, run: &str) -> Option<Self> {
        let (euros, cents) = run.split_once(',')?;
        let (is_negative, euros) = match euros.strip_prefix('-') {
            Some(euros) => (true, euros.trim_start()),
            None => (false, euros),
        };
        let total = Self {
            name: name.trim().to_string(),
            number: number.map(str::to_string),
            is_negative,
            groups: euros
                .split(char::is_whitespace)
                .map(str::to_string)
                .collect(),
            cents: cents.to_string(),
        };
        total.amount_from(total.largest_reading()?)?;
        Some(total)
    }

    /// The fund's whole name and the total, as the names of the group's first line tell.
    pub(super) fn read(&self, first_line_names: &str) -> Option<(String, i64)> {
        let largest = self.largest_reading()?;
        let start = (largest + 1..self.starts_end())
            .rev()
            .find(|&start| self.is_amount(start) && self.is_given(start, first_line_names))
            .unwrap_or(largest);
        Some((self.name_until(start), self.amount_from(start)?))
    }

    /// Where the amount starts when it takes every group that can be its thousands.
    fn largest_reading(&self) -> Option<usize> {
        (0..self.starts_end()).find(|&start| self.is_amount(start))
    }

    /// Past the last start to try: every group after a sign is the amount's.
    fn starts_end(&self) -> usize {
        if self.is_negative {
            1
        } else {
            self.groups.len()
        }
    }

    /// FPA-036 — one to three digits, then groups of three, or a number with no space.
    fn is_amount(&self, start: usize) -> bool {
        match self.groups.get(start..) {
            Some([alone]) => alone == "0" || !(alone.is_empty() || alone.starts_with('0')),
            Some([first, thousands @ ..]) => {
                (1..=3).contains(&first.len())
                    && !first.starts_with('0')
                    && thousands.iter().all(|group| group.len() == 3)
            }
            _ => false,
        }
    }

    /// FPA-037 — the first line gives the number before `start` with its fund, and the name
    /// does not end with it already.
    fn is_given(&self, start: usize, first_line_names: &str) -> bool {
        let Some(number) = start.checked_sub(1).and_then(|last| self.groups.get(last)) else {
            return false;
        };
        let before = self.name_until(start - 1);
        // As `n° 931`, `n°931` or `(931)`.
        let end_of_name = before.trim_end_matches(')').trim_end();
        let is_already_in_name = self.number.as_ref() == Some(number)
            || end_of_name.rsplit(|c: char| !c.is_ascii_digit()).next() == Some(number);
        !is_already_in_name
            && (gives_fund_number(first_line_names, number)
                || words_after_fund(first_line_names, &self.name_until(start)).is_some())
    }

    fn name_until(&self, start: usize) -> String {
        let numbers = self.groups.iter().take(start);
        std::iter::once(&self.name)
            .chain(numbers.filter(|number| !number.is_empty()))
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// In thousandths of a euro.
    fn amount_from(&self, start: usize) -> Option<i64> {
        let euros = self.groups.get(start..)?.concat();
        let cents = self.cents.parse::<i64>().ok()? * 10;
        let amount = (euros.parse::<i64>().ok()?)
            .checked_mul(1000)?
            .checked_add(cents)?;
        Some(if self.is_negative { -amount } else { amount })
    }
}

#[cfg(test)]
#[path = "stated_total_tests.rs"]
mod tests;
