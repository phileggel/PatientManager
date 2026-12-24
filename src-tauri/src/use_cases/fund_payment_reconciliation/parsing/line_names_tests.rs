use super::*;

fn read(names: &str, total: &str) -> Option<(String, String)> {
    tell_apart(names, total).map(|read| (read.fund, read.patient))
}

fn names(fund: &str, patient: &str) -> Option<(String, String)> {
    Some((fund.to_string(), patient.to_string()))
}

/// The total line's words change nothing on a line with a number, its own number
/// included: `parse_total_line` keeps it out of the name.
#[test]
fn fpa_032_the_fund_ends_after_its_number_whatever_the_total_says() {
    for total in ["la Caisse", "CPAM DE PARIS", "CPAM", "MGEN", ""] {
        assert_eq!(
            read("CPAM n° 931 DISCO ONE", total),
            names("CPAM n° 931", "DISCO ONE"),
            "{total}"
        );
    }
    assert_eq!(
        read("CPAM n°931 DISCO ONE", "la Caisse"),
        names("CPAM n°931", "DISCO ONE")
    );
}

#[test]
fn fpa_033_without_a_number_the_line_begins_with_the_total_s_whole_name() {
    assert_eq!(read("MGEN DISCO ONE", "MGEN"), names("MGEN", "DISCO ONE"));
    assert_eq!(
        read("MUTUELLE  GENERALE DISCO ONE", "Mutuelle générale"),
        names("Mutuelle générale", "DISCO ONE")
    );
}

#[test]
fn fpa_033_any_other_line_cannot_be_told_apart() {
    assert_eq!(read("MGEN DISCO ONE", "Mutuelle générale"), None);
    assert_eq!(
        read("MGEN DISCO ONE", "MGEN PARIS"),
        None,
        "a part of the name"
    );
    assert_eq!(read("MGENA DISCO", "MGEN"), None, "whole words");
    assert_eq!(read("MGEN", "MGEN PARIS SUD"), None);
    assert_eq!(read("MGEN DISCO ONE", ""), None);
}

#[test]
fn fpa_034_a_line_with_nothing_after_the_fund_cannot_be_told_apart() {
    assert_eq!(read("CPAM n° 931", "la Caisse"), None);
    assert_eq!(read("MGEN", "MGEN"), None);
}

#[test]
fn fpa_073_two_funds_are_compared_by_number_else_by_name() {
    assert!(is_same_fund("CPAM n° 931", "Cpam Paris n°931"));
    assert!(!is_same_fund("CPAM n° 931", "CPAM n° 751"));
    assert!(is_same_fund("Mutuelle générale", "MUTUELLE GENERALE"));
    assert!(!is_same_fund("CPAM n° 931", "CPAM"));
}
