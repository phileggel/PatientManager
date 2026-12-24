//! The groups of the PDF that cannot be read leave before matching (FPA-073).

use super::dto::{PdfParseResult, UnreadPdfGroup};
use crate::shared::logger::BACKEND;

/// Sets aside each group the parser could not read, and hands it back to be named to the
/// user (FPA-074), in the order of the PDF. Called once the groups without a positive
/// total have left: those are left out, read or not (FPA-077).
pub(super) fn split_out_unread_groups(
    parse_result: PdfParseResult,
) -> (PdfParseResult, Vec<UnreadPdfGroup>) {
    let (groups, unread): (Vec<_>, Vec<_>) = parse_result
        .groups
        .into_iter()
        .partition(|group| group.is_read);
    if !unread.is_empty() {
        tracing::warn!(target: BACKEND, count = unread.len(), "PDF groups set aside: names not read");
    }
    let unread = unread
        .into_iter()
        .map(|group| UnreadPdfGroup {
            fund_label: group.fund_label,
            payment_date: group.payment_date,
            total_amount: group.total_amount,
        })
        .collect();
    (
        PdfParseResult {
            groups,
            ..parse_result
        },
        unread,
    )
}
