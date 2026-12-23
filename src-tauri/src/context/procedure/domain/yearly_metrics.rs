//! #426 — the figures the dashboard shows of each year, read from every procedure.

use std::collections::{BTreeSet, HashMap, HashSet};

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};
use specta::Type;

use super::{Procedure, ProcedureType};

/// One month's figures.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct MonthMetrics {
    /// Distinct patients.
    pub patient_count: u32,
    pub procedure_count: u32,
    /// One amount per category, in the order of `YearlyMetrics::categories`.
    pub amounts: Vec<i64>,
    /// The sum of its amounts.
    pub total: i64,
}

/// A year's twelve months, January first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct MonthlyTable {
    /// Distinct patients over the whole year.
    pub patient_count: u32,
    /// The sum of its months'.
    pub procedure_count: u32,
    /// Per category, the sum of its months' amounts.
    pub amounts: Vec<i64>,
    /// The sum of its months' totals.
    pub total: i64,
    pub months: Vec<MonthMetrics>,
}

/// A year with a procedure or a payment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct YearMetrics {
    pub year: i32,
    /// By procedure date, with the billed amounts.
    pub procedures: MonthlyTable,
    /// By confirmed payment date, with the paid amounts.
    pub payments: MonthlyTable,
}

/// The figures of every year, the latest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct YearlyMetrics {
    /// The categories of the procedure types; `None` for the types without one.
    pub categories: Vec<Option<String>>,
    pub years: Vec<YearMetrics>,
}

/// What one procedure adds to a table: on which day, for whom, in which category.
struct Entry<'a> {
    date: NaiveDate,
    patient_id: &'a str,
    /// Its place in `YearlyMetrics::categories`; `None` when no type has its category.
    category: Option<usize>,
    amount: i64,
}

impl Entry<'_> {
    /// DSH-014 — a refund lowers the amount of its month; neither it nor its patient counts.
    fn counts(&self) -> bool {
        self.amount >= 0
    }
}

fn count(entries: usize) -> u32 {
    u32::try_from(entries).unwrap_or(u32::MAX)
}

fn patient_count<'a>(entries: impl Iterator<Item = &'a Entry<'a>>) -> u32 {
    count(entries.map(|e| e.patient_id).collect::<HashSet<_>>().len())
}

impl MonthlyTable {
    fn of(entries: &[Entry<'_>], year: i32, category_count: usize) -> Self {
        let of_year = || entries.iter().filter(move |e| e.date.year() == year);
        let months = (1..=12)
            .map(|month| {
                let of_month = || of_year().filter(move |e| e.date.month() == month);
                let mut amounts = vec![0; category_count];
                for entry in of_month() {
                    if let Some(amount) = entry.category.and_then(|c| amounts.get_mut(c)) {
                        *amount += entry.amount;
                    }
                }
                let counted = || of_month().filter(|e| e.counts());
                MonthMetrics {
                    patient_count: patient_count(counted()),
                    procedure_count: count(counted().count()),
                    total: amounts.iter().sum(),
                    amounts,
                }
            })
            .collect::<Vec<_>>();
        Self {
            patient_count: patient_count(of_year().filter(|e| e.counts())),
            procedure_count: months.iter().map(|m| m.procedure_count).sum(),
            amounts: (0..category_count)
                .map(|c| months.iter().filter_map(|m| m.amounts.get(c)).sum())
                .collect(),
            total: months.iter().map(|m| m.total).sum(),
            months,
        }
    }
}

impl YearlyMetrics {
    pub fn of(procedures: &[Procedure], types: &[ProcedureType]) -> Self {
        let category_of: HashMap<&str, Option<String>> = types
            .iter()
            .map(|t| (t.id.as_str(), t.category.clone().filter(|c| !c.is_empty())))
            .collect();
        let categories: Vec<Option<String>> = category_of
            .values()
            .cloned()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let place_of = |procedure: &Procedure| {
            let category = category_of
                .get(procedure.procedure_type_id.as_str())
                .and_then(Option::as_ref);
            categories.iter().position(|c| c.as_ref() == category)
        };

        let billed: Vec<Entry<'_>> = procedures
            .iter()
            .map(|p| Entry {
                date: p.procedure_date,
                patient_id: &p.patient_id,
                category: place_of(p),
                amount: p.billed_amount,
            })
            .collect();
        let paid: Vec<Entry<'_>> = procedures
            .iter()
            .filter_map(|p| {
                Some(Entry {
                    date: p.confirmed_payment_date?,
                    patient_id: &p.patient_id,
                    category: place_of(p),
                    amount: p.paid_amount.filter(|amount| *amount != 0)?,
                })
            })
            .collect();
        let years: BTreeSet<i32> = procedures
            .iter()
            .flat_map(|p| [Some(p.procedure_date), p.confirmed_payment_date])
            .flatten()
            .map(|date| date.year())
            .collect();

        Self {
            years: years
                .into_iter()
                .rev()
                .map(|year| YearMetrics {
                    year,
                    procedures: MonthlyTable::of(&billed, year, categories.len()),
                    payments: MonthlyTable::of(&paid, year, categories.len()),
                })
                .collect(),
            categories,
        }
    }
}

#[cfg(test)]
#[path = "yearly_metrics_tests.rs"]
mod tests;
