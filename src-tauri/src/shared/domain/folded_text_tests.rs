use super::*;

#[test]
fn case_and_accents_are_ignored() {
    assert_eq!(fold("Élan SANTÉ 75"), "elan sante 75");
    assert_eq!(fold("E\u{301}lan"), fold("\u{c9}lan"));
}

#[test]
fn the_spaces_around_and_between_words_are_ignored() {
    assert_eq!(fold_words("  Élan   SANTÉ "), "elan sante");
    assert_ne!(fold_words("Élan Santé"), fold_words("Élan Santé 75"));
}
