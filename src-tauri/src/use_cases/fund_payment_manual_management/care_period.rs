//! The care period of a fund payment group (FPM-361).

use std::collections::HashMap;

use chrono::NaiveDate;
use serde::Serialize;
use specta::Type;

use crate::context::fund::FundPaymentGroup;
use crate::context::procedure::Procedure;

/// FPM-361 — from the earliest to the latest date of the group's procedures.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct CarePeriod {
    pub group_id: String,
    #[specta(type = String)]
    pub start: NaiveDate,
    #[specta(type = String)]
    pub end: NaiveDate,
}

/// The period of each group, but one none of whose procedures is found.
pub(super) fn care_periods(
    groups: &[FundPaymentGroup],
    procedures: &[Procedure],
) -> Vec<CarePeriod> {
    let dates: HashMap<&str, NaiveDate> = (procedures.iter())
        .map(|p| (p.id.as_str(), p.procedure_date))
        .collect();
    (groups.iter())
        .filter_map(|group| {
            let of_group = || {
                (group.lines.iter())
                    .filter_map(|line| dates.get(line.procedure_id.as_str()).copied())
            };
            Some(CarePeriod {
                group_id: group.id.clone(),
                start: of_group().min()?,
                end: of_group().max()?,
            })
        })
        .collect()
}

#[cfg(test)]
#[path = "care_period_tests.rs"]
mod tests;
