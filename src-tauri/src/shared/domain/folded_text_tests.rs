use super::*;

#[test]
fn case_and_accents_are_ignored() {
    assert_eq!(fold("Élan SANTÉ 75"), "elan sante 75");
    assert_eq!(fold("E\u{301}lan"), fold("\u{c9}lan"));
}
