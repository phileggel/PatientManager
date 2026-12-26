use super::super::copy::CopyLine;
use super::*;

#[test]
fn asc_035_the_counts_then_the_unread_lines_then_the_text_page_by_page() {
    let line = |page, line, text: &str, is_unread| CopyLine {
        page,
        line,
        text: text.to_string(),
        is_masked: is_unread,
        is_unread,
    };
    let copy = CopiedStatement {
        lines: vec![
            line(1, 1, "un", false),
            line(1, 2, "XX", true),
            line(3, 1, "trois", false),
        ],
        page_count: 3,
        read_count: 41,
    };
    assert_eq!(
        render(&copy),
        "Lines read: 41\nUnread lines: 1\n\nPage 1, line 2: XX\n\n\
         === Page 1 ===\nun\nXX\n=== Page 2 ===\n=== Page 3 ===\ntrois\n"
    );
}
