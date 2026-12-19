use super::*;

#[test]
fn the_newest_date_comes_first_then_the_smallest_identifier() {
    let march = |d| NaiveDate::from_ymd_opt(2026, 3, d).unwrap();
    let (fourth, ninth) = (march(4), march(9));
    let mut items = vec![(fourth, "a"), (ninth, "b"), (ninth, "a")];
    items.sort_by(|x, y| newest_first((&x.0, x.1), (&y.0, y.1)));
    assert_eq!(items, vec![(ninth, "a"), (ninth, "b"), (fourth, "a")]);
}
