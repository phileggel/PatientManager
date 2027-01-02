//! PRO-330 to PRO-333 — the unpaid procedures of a period, and whom each is awaited from.

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};
use specta::Type;

use super::ListedProcedure;
use crate::context::procedure::ProcedureError;

/// PRO-332 — whom an unpaid procedure's awaited amount is awaited from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind")]
pub enum AwaitedFrom {
    Fund { fund_id: String },
    Patient,
}

/// The first day of a `YYYY-MM` month, its four and two characters digits only.
fn first_day(month: &str) -> Option<NaiveDate> {
    let (year, month) = month.split_once('-')?;
    let digits =
        |part: &str, len: usize| part.len() == len && part.bytes().all(|b| b.is_ascii_digit());
    if !digits(year, 4) || !digits(month, 2) {
        return None;
    }
    NaiveDate::from_ymd_opt(year.parse().ok()?, month.parse().ok()?, 1)
}

/// PRO-333 — a period from one valid `YYYY-MM` month to a later or equal one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnpaidPeriod {
    from: NaiveDate,
    to: NaiveDate,
}

impl UnpaidPeriod {
    /// Refuses a month that is not a valid `YYYY-MM` month, or a first month after the last.
    pub fn read(from_month: &str, to_month: &str) -> Result<Self, ProcedureError> {
        match (first_day(from_month), first_day(to_month)) {
            (Some(from), Some(to)) if from <= to => Ok(Self { from, to }),
            _ => Err(ProcedureError::UnpaidPeriodInvalid),
        }
    }
}

/// PRO-330 — the unpaid ones of `procedures` in an already valid period, in their order.
pub(crate) fn unpaid_in(
    procedures: Vec<ListedProcedure>,
    period: UnpaidPeriod,
) -> Vec<ListedProcedure> {
    let UnpaidPeriod { from, to } = period;
    let in_period = |date: NaiveDate| {
        (date.year(), date.month()) >= (from.year(), from.month())
            && (date.year(), date.month()) <= (to.year(), to.month())
    };
    procedures
        .into_iter()
        .filter(|line| in_period(line.procedure.procedure_date) && line.procedure.is_unpaid())
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::context::procedure::domain::listed;
    use crate::context::procedure::{
        ExpectedPaymentMethod, PaymentMethod, Procedure, ProcedureStatus,
    };

    fn procedure(
        id: &str,
        date: &str,
        fund: Option<&str>,
        billed: i64,
        paid: Option<i64>,
        status: ProcedureStatus,
    ) -> Procedure {
        Procedure::restore(
            id.to_string(),
            "patient-1".to_string(),
            fund.map(str::to_string),
            "type-1".to_string(),
            NaiveDate::parse_from_str(date, "%Y-%m-%d").expect("a date"),
            billed,
            PaymentMethod::None,
            None,
            None,
            paid,
            status,
        )
    }

    #[test]
    fn pro_331_the_awaited_amount_is_billed_minus_paid_never_negative() {
        let none_paid = procedure(
            "a",
            "2026-03-01",
            None,
            50_000,
            None,
            ProcedureStatus::Created,
        );
        let part_paid = procedure(
            "b",
            "2026-03-01",
            Some("f"),
            60_000,
            Some(40_000),
            ProcedureStatus::PartiallyFundPaid,
        );
        let over_paid = procedure(
            "c",
            "2026-03-01",
            Some("f"),
            60_000,
            Some(70_000),
            ProcedureStatus::PartiallyReconciled,
        );

        assert_eq!(none_paid.awaited_amount(), 50_000);
        assert_eq!(part_paid.awaited_amount(), 20_000);
        assert_eq!(over_paid.awaited_amount(), 0);
    }

    #[test]
    fn pro_332_a_procedure_with_a_fund_is_awaited_from_it_else_from_the_patient() {
        let with_fund = procedure(
            "a",
            "2026-03-01",
            Some("fund-9"),
            60_000,
            Some(40_000),
            ProcedureStatus::PartiallyFundPaid,
        );
        let without = procedure("b", "2026-03-01", None, 50_000, None, ProcedureStatus::None);

        assert_eq!(
            with_fund.awaited_from(),
            AwaitedFrom::Fund {
                fund_id: "fund-9".to_string()
            }
        );
        assert_eq!(without.awaited_from(), AwaitedFrom::Patient);
    }

    #[test]
    fn pro_332_one_to_be_paid_by_cheque_card_or_cash_is_awaited_from_the_patient() {
        use ExpectedPaymentMethod::{BankCard, Cash, Check};
        for method in [Check, BankCard, Cash] {
            let with_fund = procedure(
                "a",
                "2026-03-01",
                Some("fund-9"),
                60_000,
                None,
                ProcedureStatus::Created,
            );

            let awaited_from = with_fund.expecting(method).awaited_from();

            assert_eq!(awaited_from, AwaitedFrom::Patient, "{method:?}");
        }
    }

    #[test]
    fn pro_330_the_period_keeps_its_unpaid_procedures_oldest_first() {
        let procedures = vec![
            procedure(
                "late",
                "2026-05-31",
                None,
                50_000,
                None,
                ProcedureStatus::Created,
            ),
            procedure(
                "early",
                "2026-03-01",
                None,
                50_000,
                None,
                ProcedureStatus::None,
            ),
            procedure(
                "before",
                "2026-02-28",
                None,
                50_000,
                None,
                ProcedureStatus::Created,
            ),
            procedure(
                "after",
                "2026-06-01",
                None,
                50_000,
                None,
                ProcedureStatus::Created,
            ),
            procedure(
                "paid",
                "2026-04-10",
                Some("f"),
                50_000,
                Some(50_000),
                ProcedureStatus::FundPaid,
            ),
            procedure(
                "nothing-left",
                "2026-04-11",
                Some("f"),
                50_000,
                Some(50_000),
                ProcedureStatus::PartiallyFundPaid,
            ),
            // Awaited, but in no unpaid status: the status alone leaves it out.
            procedure(
                "reconciled-in-full",
                "2026-04-09",
                Some("f"),
                50_000,
                None,
                ProcedureStatus::Reconciled,
            ),
            procedure(
                "reconciled",
                "2026-04-12",
                Some("f"),
                50_000,
                Some(30_000),
                ProcedureStatus::PartiallyReconciled,
            ),
        ];

        let period = UnpaidPeriod::read("2026-03", "2026-05").expect("a period");
        let unpaid = unpaid_in(listed(procedures, &HashSet::new()), period);

        let ids: Vec<&str> = unpaid.iter().map(|u| u.procedure.id.as_str()).collect();
        assert_eq!(ids, vec!["early", "reconciled", "late"]);
        assert_eq!(unpaid[1].awaited_amount, 20_000);
    }

    #[test]
    fn pro_170_the_unpaid_procedures_of_one_date_keep_the_order_they_were_recorded_in() {
        let unpaid = |id, date| procedure(id, date, None, 50_000, None, ProcedureStatus::Created);
        let recorded = vec![
            unpaid("z", "2026-03-02"),
            unpaid("a", "2026-03-02"),
            unpaid("m", "2026-03-01"),
            unpaid("k", "2026-03-02"),
        ];

        let period = UnpaidPeriod::read("2026-03", "2026-03").expect("a period");
        let lines = unpaid_in(listed(recorded, &HashSet::new()), period);

        let ids: Vec<&str> = lines.iter().map(|u| u.procedure.id.as_str()).collect();
        assert_eq!(ids, vec!["m", "z", "a", "k"]);
    }

    #[test]
    fn pro_310_a_payment_after_the_period_makes_its_unpaid_procedure_overdue() {
        let late = procedure(
            "late",
            "2026-03-01",
            None,
            50_000,
            None,
            ProcedureStatus::Created,
        );
        let mark = procedure(
            "mark",
            "2026-06-01",
            Some("f"),
            50_000,
            None,
            ProcedureStatus::Reconciled,
        );
        let period = UnpaidPeriod::read("2026-03", "2026-03").expect("a period");

        let lines = unpaid_in(listed(vec![late, mark], &HashSet::new()), period);

        let marks: Vec<(&str, bool)> = lines
            .iter()
            .map(|line| (line.procedure.id.as_str(), line.is_overdue))
            .collect();
        assert_eq!(marks, [("late", true)]);
    }

    #[test]
    fn pro_333_a_reversed_or_malformed_period_is_refused() {
        for (from, to) in [
            ("2026-05", "2026-03"),
            ("2026-13", "2026-12"),
            ("2026/03", "2026-04"),
            ("2026-+3", "2026-04"),
            ("+026-03", "2026-04"),
        ] {
            let refused = UnpaidPeriod::read(from, to);

            assert!(
                matches!(refused, Err(ProcedureError::UnpaidPeriodInvalid)),
                "{from} → {to}"
            );
        }
    }
}
