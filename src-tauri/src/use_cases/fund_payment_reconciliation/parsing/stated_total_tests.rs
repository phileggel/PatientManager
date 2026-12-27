use super::super::pdf_parser::parse_pdf_text;

/// The fund's name and the total read from `par {after_par} €`, closing a payment whose
/// line begins with `line_names`.
fn read(line_names: &str, after_par: &str) -> Option<(String, i64)> {
    let result = parse_pdf_text(&format!(
        "02/05/2025 001 {line_names} CLAIRE EXEMPLE 1111111111111 SF 28/04/2025 160,00 €\n\
         Total réglé le 02/05/2025 par {after_par} €"
    ));
    let group = result.groups.into_iter().next()?;
    Some((group.fund_full_name, group.total_amount))
}

fn assert_reads(cases: &[(&str, &str, &str, i64)]) {
    for (line_names, after_par, name, amount) in cases {
        assert_eq!(
            read(line_names, after_par),
            Some(((*name).to_string(), *amount)),
            "{line_names} / {after_par}"
        );
    }
}

#[test]
fn fpa_036_the_thousands_come_after_a_space_of_any_kind_or_none() {
    assert_reads(&[
        ("MGEN", "MGEN 1 160,00", "MGEN", 1_160_000),
        ("MGEN", "MGEN 1\u{a0}160,00", "MGEN", 1_160_000),
        ("MGEN", "MGEN 1\u{202f}160,00", "MGEN", 1_160_000),
        ("MGEN", "MGEN 1160,00", "MGEN", 1_160_000),
        ("MGEN", "MGEN -1\u{a0}160,00", "MGEN", -1_160_000),
        ("MGEN", "MGEN - 160,00", "MGEN", -160_000),
        ("MGEN", "MGEN 0,50", "MGEN", 500),
        ("MGEN", "MGEN 0,00", "MGEN", 0),
    ]);
}

#[test]
fn fpa_036_a_total_written_another_way_closes_no_payment() {
    for after_par in ["MGEN 0160,00", "MGEN 00,50", "MGEN 99999999999999999999,00"] {
        assert_eq!(read("MGEN", after_par), None, "{after_par}");
        let text = format!(
            "02/05/2025 001 MGEN CLAIRE EXEMPLE 1111111111111 SF 28/04/2025 160,00 €\n\
             Total réglé le 02/05/2025 par {after_par} €"
        );
        let unread = parse_pdf_text(&text).unparsed_line_count;
        assert_eq!(
            unread, 2,
            "the total and its line are made known: {after_par}"
        );
    }
}

#[test]
fn fpa_036_a_line_s_amount_is_read_with_a_non_breaking_space() {
    let result = parse_pdf_text(
        "02/05/2025 001 MGEN CLAIRE EXEMPLE 1111111111111 SF 28/04/2025 1\u{a0}160,00 €\n\
         Total réglé le 02/05/2025 par MGEN 1\u{a0}160,00 €",
    );
    assert_eq!(result.groups.len(), 1);
    assert_eq!(result.groups[0].lines[0].amount, 1_160_000);
    assert!(result.groups[0].is_total_valid);
}

#[test]
fn fpa_037_a_number_that_cannot_be_thousands_ends_the_fund_s_name() {
    assert_reads(&[
        ("MUTUELLE 403", "MUTUELLE 403 60,00", "MUTUELLE 403", 60_000),
        ("MUTUELLE", "MUTUELLE 403 60,00", "MUTUELLE 403", 60_000),
        (
            "MUTUELLE 2403",
            "MUTUELLE 2403 160,00",
            "MUTUELLE 2403",
            160_000,
        ),
        (
            "MUTUELLE 012",
            "MUTUELLE 012 160,00",
            "MUTUELLE 012",
            160_000,
        ),
        (
            "MUTUELLE 403",
            "MUTUELLE 403 1 160,00",
            "MUTUELLE 403",
            1_160_000,
        ),
    ]);
}

#[test]
fn fpa_037_a_number_the_first_line_gives_ends_the_fund_s_name() {
    assert_reads(&[
        (
            "Mutuelle 403",
            "MUTUELLE 403 160,00",
            "MUTUELLE 403",
            160_000,
        ),
        ("MUTUELLE 12", "MUTUELLE 12 160,00", "MUTUELLE 12", 160_000),
        ("CPAM n° 931", "CPAM 931 160,00", "CPAM 931", 160_000),
        ("CPAM n° 931", "CPAM n° 931 160,00", "CPAM n° 931", 160_000),
    ]);
}

#[test]
fn fpa_037_any_other_number_is_the_total_s_thousands() {
    assert_reads(&[
        // The line does not give it.
        ("MUTUELLE", "MUTUELLE 403 160,00", "MUTUELLE", 403_160_000),
        // A number after the sign is the amount's.
        ("CPAM n° 931", "CPAM -931 160,00", "CPAM", -931_160_000),
        // The name before it already ends with it.
        (
            "CPAM n° 931",
            "CPAM n°931 931 160,00",
            "CPAM n°931",
            931_160_000,
        ),
        (
            "CPAM n° 931",
            "CPAM (931) 931 160,00",
            "CPAM (931)",
            931_160_000,
        ),
        ("MUTUELLE 2", "MUTUELLE 2 2 160,00", "MUTUELLE 2", 2_160_000),
        (
            "MUTUELLE n° 2",
            "MUTUELLE (n° 2) 2 160,00",
            "MUTUELLE",
            2_160_000,
        ),
    ]);
}
