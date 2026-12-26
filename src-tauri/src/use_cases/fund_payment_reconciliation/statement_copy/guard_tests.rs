use super::super::copy::CopyLine;
use super::*;

fn copy(lines: &[(&str, bool)]) -> CopiedStatement {
    CopiedStatement {
        lines: (lines.iter().zip(1..))
            .map(|((text, is_masked), line)| CopyLine {
                page: 3,
                line,
                text: (*text).to_string(),
                is_masked: *is_masked,
                is_unread: false,
            })
            .collect(),
        page_count: 3,
        read_count: 0,
    }
}

fn known(names: &[&str], ssns: &[&str]) -> KnownData {
    KnownData {
        patient_names: names.iter().map(|name| (*name).to_string()).collect(),
        ssns: ssns.iter().map(|ssn| (*ssn).to_string()).collect(),
        fund_identifiers: Vec::new(),
    }
}

#[test]
fn asc_034_each_place_is_given_with_what_it_holds() {
    let places = real_data_places(
        &copy(&[
            ("rien", false),
            ("x MARTIN CLAIRE y", false),
            ("2000000000001", false),
        ]),
        &known(&["Claire Martin"], &["2000000000001"]),
    );
    assert_eq!(
        places,
        [
            RealDataPlace {
                page: 3,
                line: 2,
                kind: RealDataKind::Name
            },
            RealDataPlace {
                page: 3,
                line: 3,
                kind: RealDataKind::Ssn
            },
        ]
    );
}

#[test]
fn asc_030_a_whole_name_is_found_in_any_order_case_accent_or_hyphen() {
    let known = known(&["Hélène D'Arc-Vassé"], &[]);
    for found in [
        "HELENE D'ARC VASSE",
        "1 d’arc-vassé hélène 2",
        "Vassé, Hélène d'Arc",
    ] {
        assert_eq!(
            real_data_places(&copy(&[(found, false)]), &known).len(),
            1,
            "{found}"
        );
    }
    for left in [
        "HELENE VASSE",
        "HELENE PAUL D'ARC VASSE",
        "HELENES D'ARC VASSE",
    ] {
        assert_eq!(
            real_data_places(&copy(&[(left, false)]), &known),
            [],
            "{left}"
        );
    }
}

#[test]
fn asc_030_a_name_of_one_word_and_an_empty_value_refuse_nothing() {
    let known = known(&["Caisse", "", "O'Neil"], &["", " "]);
    let copy = copy(&[("par la Caisse O'Neil 38,40 €", false)]);
    assert_eq!(real_data_places(&copy, &known), []);
}

#[test]
fn asc_030_an_ssn_is_found_whatever_its_spaces() {
    let copy = copy(&[("n° 2 00 00 00 000 001 SF", false)]);
    let places = real_data_places(&copy, &known(&[], &["2000000000001"]));
    assert_eq!(places.len(), 1);
}

#[test]
fn asc_030_a_masked_text_is_not_compared() {
    let copy = copy(&[("XXX XXXX 9999999999999", true)]);
    let known = known(&["Xxx Xxxx"], &["9999999999999"]);
    assert_eq!(real_data_places(&copy, &known), []);
}
