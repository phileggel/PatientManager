//! What the settlement items of a line cover of its amount (BAS-091, BAS-094, BAS-113).

use serde::{Deserialize, Serialize};
use specta::Type;

/// BAS-113 — the items chosen for a line: groups or procedures, never both.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
#[serde(tag = "type")]
pub enum ChosenItems {
    Groups { group_ids: Vec<String> },
    Procedures { procedure_ids: Vec<String> },
}

/// How far the items go against the line's amount.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
pub enum CoverExtent {
    /// No item.
    Nothing,
    Short,
    Exact,
    /// Refused as an assignment (BAS-094).
    Over,
}

/// BAS-091 — the balance of a line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct LineCover {
    pub covered_amount: i64,
    /// What separates the items from the line's amount, never below 0: left uncovered when
    /// `Short`, in excess when `Over`.
    pub gap_amount: i64,
    pub extent: CoverExtent,
}

impl LineCover {
    /// The cover `item_amounts` give a line of `line_amount`.
    pub(super) fn of(line_amount: i64, item_amounts: &[i64]) -> Self {
        let covered_amount: i64 = item_amounts.iter().sum();
        let extent = if item_amounts.is_empty() {
            CoverExtent::Nothing
        } else if covered_amount < line_amount {
            CoverExtent::Short
        } else if covered_amount == line_amount {
            CoverExtent::Exact
        } else {
            CoverExtent::Over
        };
        Self {
            covered_amount,
            gap_amount: (line_amount - covered_amount).abs(),
            extent,
        }
    }
}

#[cfg(test)]
#[path = "cover_tests.rs"]
mod tests;
