use super::one_line;

#[test]
fn a_run_of_control_characters_becomes_one_space() {
    for text in [
        "Claire\nMartin",
        "Claire \r\n Martin",
        "\tClaire\0Martin\n",
        "Claire\u{a0}\u{b}\u{7f}\u{202f}Martin",
    ] {
        assert_eq!(one_line(text), "Claire Martin");
    }
}

#[test]
fn a_text_without_control_characters_is_unchanged() {
    assert_eq!(one_line(" Claire  Martin "), " Claire  Martin ");
}
