/// EXI-085 — a text on one line: each run of control characters, a line break or a tab, becomes one
/// space, with the spaces around it. A text without any is unchanged.
pub(super) fn one_line(text: &str) -> String {
    if !text.contains(char::is_control) {
        return text.to_string();
    }
    text.split(char::is_control)
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
#[path = "one_line_tests.rs"]
mod tests;
