use super::*;

fn funds(identifiers: &[&str]) -> Vec<Fund> {
    identifiers
        .iter()
        .map(|i| Fund::restore(format!("id-{i}"), i.to_string(), "Name".to_string()))
        .collect()
}

fn named(recorded: &[&str], identifier: &str) -> Vec<String> {
    same_funds(&funds(recorded), identifier)
        .into_iter()
        .map(|fund| fund.fund_identifier.clone())
        .collect()
}

#[test]
fn fpa_055_the_same_words_are_the_same_fund_whatever_the_case_the_accents_and_the_spaces() {
    for other in [
        "MUTUELLE GENERALE",
        "Mutuelle Générale",
        " mutuelle  generale ",
    ] {
        assert!(is_same_identifier("Mutuelle générale", other), "{other}");
    }
}

#[test]
fn fpa_055_a_longer_name_or_another_number_is_another_fund() {
    assert!(!is_same_identifier(
        "Mutuelle générale",
        "Mutuelle générale de Paris"
    ));
    assert!(!is_same_identifier("93", "931"));
    assert!(named(&["Mutuelle générale"], "Mutuelle générale de Paris").is_empty());
}

#[test]
fn fpa_057_the_fund_spelled_so_comes_first() {
    let recorded = ["MUTUELLE GENERALE", "Mutuelle générale"];
    assert_eq!(
        named(&recorded, "Mutuelle générale "),
        ["Mutuelle générale", "MUTUELLE GENERALE"]
    );
}

#[test]
fn fpa_057_else_capitals_then_small_letters_then_accents_their_capitals_first() {
    let recorded = ["élan", "elan", "Élan", "Elan", "ELAN"];
    assert_eq!(
        named(&recorded, "eLAN"),
        ["ELAN", "Elan", "elan", "Élan", "élan"]
    );
}
