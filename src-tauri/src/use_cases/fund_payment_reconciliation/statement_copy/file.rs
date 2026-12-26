use std::fmt::Write as _;

use super::copy::CopiedStatement;

/// The line that opens a page of the copy (ASC-035).
pub fn page_heading(page: u32) -> String {
    format!("=== Page {page} ===")
}

/// ASC-035 — the counts, the unread lines, then the text page by page.
pub(super) fn render(copy: &CopiedStatement) -> String {
    let mut out = String::new();
    // Writing to a String cannot fail.
    let _ = writeln!(out, "Lines read: {}", copy.read_count);
    let _ = writeln!(out, "Unread lines: {}\n", copy.unread().count());
    for unread in copy.unread() {
        let (page, line, text) = (unread.page, unread.line, &unread.text);
        let _ = writeln!(out, "Page {page}, line {line}: {text}");
    }
    out.push('\n');
    for page in 1..=copy.page_count {
        let _ = writeln!(out, "{}", page_heading(page));
        for line in copy.lines.iter().filter(|line| line.page == page) {
            let _ = writeln!(out, "{}", line.text);
        }
    }
    out
}

#[cfg(test)]
#[path = "file_tests.rs"]
mod tests;
