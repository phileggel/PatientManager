//! The date a form sends as `YYYY-MM-DD` (PRO-125, FPM-200, REF-045, BSM-020), read once for every form.

use chrono::NaiveDate;

/// A four-digit year, then a month and a day of one or two digits, naming a real
/// day; `None` otherwise. Chrono alone would also take a short year, a sign or
/// inner spaces. The caller trims the text and tells a missing date apart.
pub fn read_iso_date(date: &str) -> Option<NaiveDate> {
    let shaped = matches!(
        date.split('-').map(str::len).collect::<Vec<_>>().as_slice(),
        [4, 1..=2, 1..=2]
    );
    (shaped && date.chars().all(|c| c.is_ascii_digit() || c == '-'))
        .then(|| NaiveDate::parse_from_str(date, "%Y-%m-%d").ok())
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_read_iso_date_month_and_day_of_one_or_two_digits_reads_the_day() {
        let expected = NaiveDate::from_ymd_opt(2026, 3, 5);
        assert_eq!(read_iso_date("2026-03-05"), expected);
        assert_eq!(read_iso_date("2026-3-5"), expected);
    }

    #[test]
    fn test_read_iso_date_other_shape_or_no_real_day_reads_nothing() {
        for date in [
            "2026-02-31",
            "26-03-05",
            "+2026-03-05",
            "2026-03- 5",
            "2026/03/05",
            "",
            "2026-003-05",
        ] {
            assert_eq!(read_iso_date(date), None, "{date}");
        }
    }
}
