use std::ops::Range;
use std::sync::OnceLock;

use chrono::NaiveDate;
use regex::Regex;

use crate::context::fund::FundPaymentGroup;
use crate::use_cases::fund_payment_reconciliation::dto::{
    NormalizedPdfLine, PdfDateRange, PdfParseResult, PdfProcedureGroup,
};
use crate::use_cases::fund_payment_reconciliation::parsing::dates::{
    convert_french_date_to_naive_date, parse_date_range,
};
use crate::use_cases::fund_payment_reconciliation::parsing::line_names::read_group_names;
use crate::use_cases::fund_payment_reconciliation::parsing::stated_total::StatedTotal;

/// Parse a French date string (DD/MM/YYYY) into NaiveDate.
/// Returns None on failure so callers can treat the line as unparsed.
fn parse_french_date(s: &str) -> Option<NaiveDate> {
    convert_french_date_to_naive_date(s).ok()
}

/// Data line regex pattern (SSN as anchor)
const DATA_LINE_PATTERN: &str = r"^\s*(\d{2}/\d{2}/\d{4})\s+(\d+)\s+(.+)\s+(\d{13})\s+([A-Z]{1,4})\s+(\d{2}/\d{2}/\d{4}(?:\s+au\s+\d{2}/\d{2}/\d{4})?)\s+(-?[\d\s]+,\d{2})\s*€?\s*$";

/// Each pattern compiled once. It is always valid; the crate denies `expect_used`, so a
/// failure would leave every line unread.
fn compiled(cell: &'static OnceLock<Option<Regex>>, pattern: &str) -> Option<&'static Regex> {
    cell.get_or_init(|| Regex::new(pattern).ok()).as_ref()
}

fn data_line_regex() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    compiled(&RE, DATA_LINE_PATTERN)
}

fn total_line_regex() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    compiled(&RE, TOTAL_LINE_PATTERN)
}

/// Parse a French-formatted amount string into i64 thousandths of a euro
fn parse_amount(raw: &str) -> Option<i64> {
    let cleaned: String = raw.chars().filter(|c| !c.is_whitespace()).collect();
    let normalized = cleaned.replace(',', ".");
    let euros: f64 = normalized.parse().ok()?;
    Some((euros * 1000.0).round() as i64)
}

/// Internal raw data line (private — never leaves this module)
struct RawDataLine {
    line_index: u32,
    payment_date_raw: String,
    invoice_number: String,
    fund_name: String,
    ssn: String,
    nature: String,
    procedure_date_raw: String,
    amount: i64,
}

fn parse_raw_data_line(line: &str, line_index: u32) -> Option<RawDataLine> {
    let caps = data_line_regex()?.captures(line.trim())?;
    let amount = parse_amount(caps.get(7)?.as_str())?;
    Some(RawDataLine {
        line_index,
        payment_date_raw: caps.get(1)?.as_str().to_string(),
        invoice_number: caps.get(2)?.as_str().to_string(),
        fund_name: caps.get(3)?.as_str().trim().to_string(),
        ssn: caps.get(4)?.as_str().to_string(),
        nature: caps.get(5)?.as_str().to_string(),
        procedure_date_raw: caps.get(6)?.as_str().to_string(),
        amount,
    })
}

/// Normalize a RawDataLine into a NormalizedPdfLine, its fund and patient still together
/// in `fund_name`: `read_group_names` tells them apart.
/// Returns None if date parsing fails (line counted as unparsed).
fn normalize_data_line(raw: RawDataLine) -> Option<NormalizedPdfLine> {
    let payment_date = parse_french_date(&raw.payment_date_raw)?;
    let (procedure_start_date, procedure_end_date) =
        parse_date_range(&raw.procedure_date_raw).ok()?;
    let is_period = raw.procedure_date_raw.contains(" au ");

    Some(NormalizedPdfLine {
        line_index: raw.line_index,
        payment_date,
        invoice_number: raw.invoice_number,
        fund_name: raw.fund_name,
        patient_name: String::new(),
        ssn: raw.ssn,
        nature: raw.nature,
        procedure_start_date,
        procedure_end_date,
        is_period,
        amount: raw.amount,
    })
}

// --- Total line ---

/// The amount is signed: the total is negative when the fund takes money back
/// (FPA-070), exactly as a data line's amount can be.
const TOTAL_LINE_PATTERN: &str = r"^Total réglé le (\d{2}/\d{2}/\d{4})\s+par\s+(.+?)\s*(?:\(n°\s*(\d+)\s*\))?\s+(-?[\d\s]+,\d{2})\s*€?\s*$";

struct ParsedTotal {
    payment_date: NaiveDate,
    stated: StatedTotal,
}

fn parse_total_line(line: &str) -> Option<ParsedTotal> {
    let caps = total_line_regex()?.captures(line.trim())?;
    let number = caps.get(3).map(|number| number.as_str());
    Some(ParsedTotal {
        payment_date: parse_french_date(caps.get(1)?.as_str())?,
        stated: StatedTotal::new(caps.get(2)?.as_str(), number, caps.get(4)?.as_str())?,
    })
}

/// Where a line the import recognises holds its names and numbers, and its amount
/// (ASC-010, ASC-015).
pub(crate) struct LineParts {
    pub(crate) is_payment: bool,
    /// From the invoice number to the SSN, or the fund's name with its number.
    pub(crate) names: Range<usize>,
    pub(crate) amount: Range<usize>,
}

/// The parts of a trimmed line, the amount with every number written before it; `None` when it is neither a payment line nor a total line.
pub(crate) fn line_parts(line: &str) -> Option<LineParts> {
    let is_payment = parse_raw_data_line(line, 0).is_some();
    // The group after the names, then the amount's.
    let (regex, after_names, amount) = if is_payment {
        (data_line_regex()?, 5, 7)
    } else {
        parse_total_line(line)?;
        (total_line_regex()?, 4, 4)
    };
    let caps = regex.captures(line)?;
    Some(LineParts {
        is_payment,
        names: caps.get(2)?.start()..caps.get(after_names)?.start(),
        amount: caps.get(amount)?.range(),
    })
}

/// The group a total line closes, its names read; `None` when no line of it is left.
fn read_group(total: ParsedTotal, mut lines: Vec<NormalizedPdfLine>) -> Option<PdfProcedureGroup> {
    let (fund_full_name, total_amount) = total.stated.read(&lines.first()?.fund_name)?;
    let read_fund = read_group_names(&mut lines, &fund_full_name);
    let is_read = read_fund.is_some();
    let lines_total: i64 = lines.iter().map(|l| l.amount).sum();
    // FPA-073 — an unread group is set aside, its total not compared; one whose total is
    // not positive is left out, read or not, and compared (FPA-077, FPA-020A).
    let is_compared = is_read || !FundPaymentGroup::accepts_total(total_amount);

    Some(PdfProcedureGroup {
        fund_label: read_fund.unwrap_or_else(|| fund_full_name.clone()),
        fund_full_name,
        payment_date: total.payment_date,
        total_amount,
        is_read,
        is_total_valid: !is_compared || lines_total == total_amount,
        lines_total,
        lines,
    })
}

/// A line that looks like a payment line and is not recognised is not read (FPA-030).
fn looks_like_a_payment_line(line: &str) -> bool {
    line.contains('/') && line.chars().any(|c| c.is_ascii_digit()) && line.chars().count() > 30
}

/// How many of the lines that could not be read are shown (FPA-031).
const MAX_SAMPLES: usize = 5;

/// Parse PDF text into a normalized PdfParseResult.
/// French date parsing happens here — lines with unparseable dates are counted
/// as unparsed rather than propagating errors.
pub fn parse_pdf_text(text: &str) -> PdfParseResult {
    read_statement(text).0
}

/// The indexes, among the lines of the text, of those the import could not read
/// (FPA-030, FPA-035), in order.
pub(crate) fn unread_line_indexes(text: &str) -> Vec<usize> {
    read_statement(text).1
}

fn read_statement(text: &str) -> (PdfParseResult, Vec<usize>) {
    let all_lines: Vec<&str> = text.lines().collect();

    let mut raw_data_lines: Vec<(usize, RawDataLine)> = Vec::new();
    let mut total_lines: Vec<(usize, ParsedTotal)> = Vec::new();
    let mut unparsed: Vec<usize> = Vec::new();

    for (idx, line) in all_lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        if let Some(raw) = parse_raw_data_line(trimmed, idx as u32) {
            raw_data_lines.push((idx, raw));
        } else if let Some(total) = parse_total_line(trimmed) {
            total_lines.push((idx, total));
        } else if looks_like_a_payment_line(trimmed) {
            unparsed.push(idx);
        }
    }

    let mut groups = Vec::new();
    // FPA-035 — the lines that belong to no group.
    let mut unclosed = Vec::new();
    let mut raw_data_lines = raw_data_lines.into_iter().peekable();

    for (total_idx, total) in total_lines {
        let mut lines = Vec::new();
        while let Some((line_idx, raw)) =
            raw_data_lines.next_if(|(line_idx, _)| *line_idx < total_idx)
        {
            match normalize_data_line(raw) {
                Some(line) if line.payment_date == total.payment_date => lines.push(line),
                Some(line) => {
                    unparsed.push(line_idx);
                    unclosed.push(line);
                }
                None => unparsed.push(line_idx),
            }
        }
        groups.extend(read_group(total, lines));
    }

    for (line_idx, raw) in raw_data_lines {
        unparsed.push(line_idx);
        unclosed.extend(normalize_data_line(raw));
    }

    // FPA-031 — the first ones in the order of the statement.
    unparsed.sort_unstable();
    let result = PdfParseResult {
        groups,
        unparsed_line_count: unparsed.len() as u32,
        unparsed_lines: (unparsed.iter())
            .filter_map(|&idx| all_lines.get(idx))
            .take(MAX_SAMPLES)
            .map(|line| line.trim().to_string())
            .collect(),
        unclosed_dates: PdfDateRange::covering(&unclosed),
    };
    (result, unparsed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_data_line_valid() {
        let line = "02/05/2025 012345678 CPAM n° 931 DISCO ONE 1234567890123 SF 28/04/2025 38,40 €";
        let result = parse_raw_data_line(line, 42);
        assert!(result.is_some());
        let parsed = result.unwrap();
        assert_eq!(parsed.line_index, 42);
        assert_eq!(parsed.payment_date_raw, "02/05/2025");
        assert_eq!(parsed.ssn, "1234567890123");
        assert_eq!(parsed.amount, 38400);
    }

    #[test]
    fn test_parse_pdf_text_full_document() {
        let text = r#"
02/05/2025 012345678 CPAM n° 931 DISCO ONE 1234567890123 SF 28/04/2025 38,40 €
Total réglé le 02/05/2025 par la Caisse (n° 931) 38,40 €"#;

        let result = parse_pdf_text(text);
        assert_eq!(result.groups.len(), 1);
        let line = &result.groups[0].lines[0];
        assert_eq!(line.line_index, 1);
        assert_eq!(
            line.payment_date,
            NaiveDate::from_ymd_opt(2025, 5, 2).unwrap()
        );
        assert_eq!(
            line.procedure_start_date,
            NaiveDate::from_ymd_opt(2025, 4, 28).unwrap()
        );
        assert!(!line.is_period);
    }

    #[test]
    fn test_parse_amount_valid_formats() {
        assert_eq!(parse_amount("38,40").unwrap(), 38400);
        assert_eq!(parse_amount("100,00").unwrap(), 100000);
        assert_eq!(parse_amount("1 234,56").unwrap(), 1234560);
    }

    #[test]
    fn test_parse_amount_invalid() {
        assert_eq!(parse_amount("invalid"), None);
        assert_eq!(parse_amount(""), None);
    }

    #[test]
    fn test_parse_data_line_invalid() {
        let line = "This is not a valid data line";
        assert!(parse_raw_data_line(line, 0).is_none());
    }

    #[test]
    fn test_parse_data_line_with_period() {
        let line = "02/05/2025 012345678 CPAM n° 931 PATIENT TEST 1234567890123 SF 28/04/2025 au 30/04/2025 76,80 €";
        let raw = parse_raw_data_line(line, 0).unwrap();
        assert!(raw.procedure_date_raw.contains(" au "));
        let normalized = normalize_data_line(raw).unwrap();
        assert!(normalized.is_period);
        assert_eq!(
            normalized.procedure_start_date,
            NaiveDate::from_ymd_opt(2025, 4, 28).unwrap()
        );
        assert_eq!(
            normalized.procedure_end_date,
            NaiveDate::from_ymd_opt(2025, 4, 30).unwrap()
        );
    }

    #[test]
    fn test_parse_pdf_multiple_lines_same_group() {
        let text = r#"
02/05/2025 001 CPAM n° 931 LINE ONE 1111111111111 SF 28/04/2025 25,00 €
02/05/2025 002 CPAM n° 931 LINE TWO 2222222222222 SF 28/04/2025 15,00 €
Total réglé le 02/05/2025 par la Caisse (n° 931) 40,00 €"#;

        let result = parse_pdf_text(text);
        assert_eq!(result.groups.len(), 1);
        assert_eq!(result.groups[0].lines.len(), 2);
        assert_eq!(result.groups[0].total_amount, 40000);
    }

    /// FPA-070 — the fund takes money back: the group's total line is negative.
    /// It is still that group's total line; read as anything else, its lines
    /// would join the next group under a fund label that is not theirs.
    #[test]
    fn test_fpa_070_a_negative_total_line_closes_its_own_group() {
        let text = r#"
18/08/2026 001 CPAM n° 951 PATIENT ONE 1111111111111 SF 02/07/2026 -23,00 €
18/08/2026 002 CPAM n° 951 PATIENT ONE 1111111111111 SF 02/07/2026 -3,50 €
Total réglé le 18/08/2026 par la Caisse d'assurance maladie du Val-d'Oise (n° 951 ) -26,50 €
19/08/2026 003 CPAM n° 771 PATIENT TWO 2222222222222 SF 03/08/2026 24,00 €
Total réglé le 19/08/2026 par la Caisse d'assurance maladie de Seine-et-Marne (n° 771 ) 24,00 €"#;

        let result = parse_pdf_text(text);

        let summary: Vec<(&str, i64, usize, bool)> = result
            .groups
            .iter()
            .map(|g| {
                (
                    g.fund_label.as_str(),
                    g.total_amount,
                    g.lines.len(),
                    g.is_total_valid,
                )
            })
            .collect();
        assert_eq!(
            summary,
            [
                ("CPAM n° 951", -26_500, 2, true),
                ("CPAM n° 771", 24_000, 1, true)
            ]
        );
        for group in &result.groups {
            for line in &group.lines {
                assert_eq!(
                    line.fund_name, group.fund_label,
                    "a line keeps its group's fund"
                );
            }
        }
        assert_eq!(result.unparsed_line_count, 0);
    }

    #[test]
    fn test_parse_pdf_multiple_groups() {
        let text = r#"
02/05/2025 001 CPAM n° 931 PATIENT ONE 1111111111111 SF 28/04/2025 25,00 €
Total réglé le 02/05/2025 par la Caisse (n° 931) 25,00 €
03/05/2025 002 MGEN PATIENT TWO 2222222222222 SF 28/04/2025 50,00 €
Total réglé le 03/05/2025 par MGEN 50,00 €"#;

        let result = parse_pdf_text(text);
        assert_eq!(result.groups.len(), 2);
    }

    #[test]
    fn test_parse_pdf_with_unparsed_lines() {
        let text = r#"
02/05/2025 001 CPAM n° 931 PATIENT 1234567890123 SF 28/04/2025 25,00 €
Malformed line with 02/05/2025 and some data 123456 that won't parse
Total réglé le 02/05/2025 par la Caisse (n° 931) 25,00 €"#;

        let result = parse_pdf_text(text);
        assert!(result.unparsed_line_count > 0);
        assert_eq!(result.groups.len(), 1);
    }

    #[test]
    fn fpa_030_a_header_and_a_short_line_are_not_counted() {
        let text = "Relevé de vos paiements de la période du mois de septembre\n\
            Édité le 02/05/2025 à été reçu\n\
            éééééééééé 02/05/2025 ééééééé 1\n";

        let read = parse_pdf_text(text);

        // No slash; 30 characters, more in bytes; 31 characters.
        assert_eq!(read.unparsed_line_count, 1);
        assert_eq!(read.unparsed_lines, ["éééééééééé 02/05/2025 ééééééé 1"]);
    }

    #[test]
    fn fpa_031_five_lines_at_most_are_given_one_of_an_impossible_date_included() {
        let impossible = "02/05/2025 001 CPAM n° 931 PATIENT 1234567890123 SF 31/02/2025 25,00 €";
        let total = "Total réglé le 02/05/2025 par la Caisse (n° 931) 25,00 €";
        let read = parse_pdf_text(&format!("{impossible}\n{total}"));
        assert_eq!(read.unparsed_line_count, 1);
        assert_eq!(read.unparsed_lines, [impossible]);

        let malformed = "Malformed line with 02/05/2025 and some data 123456\n".repeat(7);
        let read = parse_pdf_text(&malformed);
        assert_eq!(
            (read.unparsed_line_count, read.unparsed_lines.len()),
            (7, 5)
        );
    }

    #[test]
    fn test_parse_empty_pdf() {
        let result = parse_pdf_text("");
        assert_eq!(result.groups.len(), 0);
    }

    #[test]
    fn test_parse_pdf_invalid_total() {
        let text = r#"
02/05/2025 001 CPAM n° 931 PATIENT 1234567890123 SF 28/04/2025 25,00 €
Total réglé le 02/05/2025 par la Caisse (n° 931) 50,00 €"#;

        let result = parse_pdf_text(text);
        assert_eq!(result.groups.len(), 1);
        assert!(!result.groups[0].is_total_valid);
        assert_eq!(
            result.groups[0].lines_total, 25_000,
            "FPA-020: the sum of its lines"
        );
        assert_eq!(result.groups[0].total_amount, 50_000);
    }

    #[test]
    fn test_group_payment_date_is_naive_date() {
        let text = r#"
02/05/2025 001 CPAM n° 931 PATIENT 1234567890123 SF 28/04/2025 25,00 €
Total réglé le 02/05/2025 par la Caisse (n° 931) 25,00 €"#;

        let result = parse_pdf_text(text);
        assert_eq!(
            result.groups[0].payment_date,
            NaiveDate::from_ymd_opt(2025, 5, 2).unwrap()
        );
    }

    /// What a group says of itself: label, read or not, total valid, and its lines' names.
    type GroupSeen<'a> = (&'a str, bool, bool, Vec<(&'a str, &'a str)>);

    fn seen(group: &PdfProcedureGroup) -> GroupSeen<'_> {
        let names = group.lines.iter();
        (
            &group.fund_label,
            group.is_read,
            group.is_total_valid,
            names
                .map(|l| (l.fund_name.as_str(), l.patient_name.as_str()))
                .collect(),
        )
    }

    /// The lines of a group share one label: the candidates are grouped by it.
    #[test]
    fn the_lines_of_a_group_take_the_label_of_its_first() {
        let result = parse_pdf_text(
            "02/05/2025 001 CPAM n° 931 LINE ONE 1111111111111 SF 28/04/2025 25,00 €\n\
             02/05/2025 002 CPAM n°931 LINE TWO 2222222222222 SF 28/04/2025 15,00 €\n\
             Total réglé le 02/05/2025 par la Caisse (n° 751) 40,00 €",
        );
        assert_eq!(
            seen(&result.groups[0]),
            (
                "CPAM n° 931",
                true,
                true,
                vec![("CPAM n° 931", "LINE ONE"), ("CPAM n° 931", "LINE TWO")]
            )
        );
    }

    #[test]
    fn fpa_073_a_line_with_another_fund_makes_its_group_unread() {
        let result = parse_pdf_text(
            "02/05/2025 001 CPAM n° 931 LINE ONE 1111111111111 SF 28/04/2025 25,00 €\n\
             02/05/2025 002 CPAM n° 751 LINE TWO 2222222222222 SF 28/04/2025 15,00 €\n\
             Total réglé le 02/05/2025 par la Caisse (n° 931) 99,00 €\n\
             03/05/2025 003 CPAM n° 931 LINE THREE 3333333333333 SF 28/04/2025 10,00 €\n\
             Total réglé le 03/05/2025 par la Caisse (n° 931) 10,00 €",
        );
        assert_eq!(
            seen(&result.groups[0]),
            (
                "la Caisse",
                false,
                true, // its total is not compared
                vec![("CPAM n° 931 LINE ONE", ""), ("CPAM n° 751 LINE TWO", "")]
            )
        );
        assert!(result.groups[1].is_read, "the next group is read as usual");
    }

    /// FPA-077, FPA-020A — left out, so compared.
    #[test]
    fn fpa_077_an_unread_group_that_is_not_positive_has_its_total_compared() {
        let result = parse_pdf_text(
            "02/05/2025 001 MGEN LINE ONE 1111111111111 SF 28/04/2025 -25,00 €\n\
             Total réglé le 02/05/2025 par Mutuelle -30,00 €",
        );
        let group = &result.groups[0];
        assert_eq!((group.is_read, group.is_total_valid), (false, false));
    }

    /// FPA-031 — the first five in the order of the statement, whatever made each one unread.
    #[test]
    fn fpa_031_the_unread_lines_are_shown_in_the_order_of_the_statement() {
        let impossible_date =
            "31/02/2025 001 CPAM n° 931 LINE ONE 1111111111111 SF 28/04/2025 25,00 €";
        let not_recognised = "02/05/2025 002 CPAM n° 931 LINE TWO 2222 SF 28/04/2025 15,00 €";
        let no_total = "02/05/2025 003 CPAM n° 931 LINE THREE 3333333333333 SF 28/04/2025 10,00 €";
        let result = parse_pdf_text(&format!(
            "{impossible_date}\n\
             02/05/2025 004 CPAM n° 931 LINE FOUR 4444444444444 SF 28/04/2025 10,00 €\n\
             {not_recognised}\n\
             Total réglé le 02/05/2025 par la Caisse (n° 931) 10,00 €\n\
             {no_total}"
        ));
        assert_eq!(result.unparsed_line_count, 3);
        assert_eq!(
            result.unparsed_lines,
            [impossible_date, not_recognised, no_total]
        );
    }
}
