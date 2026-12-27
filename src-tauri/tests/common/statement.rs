//! A statement's line, as the tests of a validation give it.

use chrono::NaiveDate;
use patient_manager_app::use_cases::fund_payment_reconciliation::CandidateLine;

/// The first line of a statement, over any date, that pays all of its payment.
pub fn whole_payment(amount: i64, procedure_ids: Vec<String>) -> CandidateLine {
    CandidateLine {
        line_index: 0,
        procedure_start_date: NaiveDate::from_ymd_opt(2020, 1, 1).unwrap(),
        procedure_end_date: NaiveDate::from_ymd_opt(2030, 12, 31).unwrap(),
        amount,
        procedure_ids,
    }
}
