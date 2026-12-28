use super::PairReason::{CloseNames, SameName, SwappedNames};
use super::*;

fn reason(a: &str, b: &str) -> Option<PairReason> {
    let there = ComparedName::new(a).reason_with(&ComparedName::new(b));
    let back = ComparedName::new(b).reason_with(&ComparedName::new(a));
    assert_eq!(there, back, "{a} / {b}: a pair has no direction");
    there
}

#[test]
fn pdu_017_names_one_mistake_apart_in_any_word_order_are_close() {
    for (a, b, expected) in [
        ("Claire Martin", "Clare Martin", Some(CloseNames)),
        ("Hugo Petit", "Hugo Petti", Some(CloseNames)),
        ("Hugo Petit", "Petit Hugo", Some(SwappedNames)),
        ("Hugo Petit", "Petit Hugoo", Some(CloseNames)),
        ("Anne-Lise Roy", "Annelise Roy", Some(CloseNames)),
        ("Léa Moreau", "Léo Moreau", Some(CloseNames)),
        ("Claire Martin", "Clara Martin", None),
        ("Claire Martin", "Claire M Martin", None),
        ("Claire Martin", "Claire Marie Martin", None),
        ("Philippe Roy", "Filipe Roy", None),
    ] {
        assert_eq!(reason(a, b), expected, "{a} / {b}");
    }
}

#[test]
fn pdu_017_hyphens_apostrophes_and_repeated_spaces_are_one_space() {
    assert_eq!(reason("Anne-Lise Roy", "Anne  Lise Roy"), Some(CloseNames));
    assert_eq!(reason("Jeanne d'Arcy", "Jeanne D’Arcy"), Some(CloseNames));
    assert_eq!(reason("Roy Anne-Lise", "Anne Lise Roy"), Some(SwappedNames));
}

#[test]
fn pdu_017_one_mistake_alone_wherever_it_is() {
    assert_eq!(reason("Emma Roux", "Emmy Roux"), Some(CloseNames));
    assert_eq!(reason("Emma Roux", "mEma Roux"), Some(CloseNames));
    assert_eq!(reason("Emma Roux", "Emma Rouxx"), Some(CloseNames));
    assert_eq!(reason("Emma Roux", "Emmy Rous"), None, "one in each word");
    assert_eq!(reason("Emma Roux", "Amme Roux"), None, "letters apart");
}

#[test]
fn pdu_017_a_word_written_twice_counts_twice() {
    assert_eq!(reason("Ali Ali", "Ali"), None);
    assert_eq!(reason("Ali Ali", "Ali Alo"), Some(CloseNames));
}

#[test]
fn pdu_010_the_same_name_comes_before_a_close_one() {
    assert_eq!(reason(" Dubois Élodie", "DUBOIS elodie "), Some(SameName));
}

#[test]
fn a_name_with_no_letter_is_close_to_none() {
    assert_eq!(reason("", "A"), None);
    assert_eq!(reason("-", "'"), None);
}
