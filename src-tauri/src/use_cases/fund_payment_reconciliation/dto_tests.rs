use super::*;

fn day(month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, month, day).unwrap()
}

fn line(start: NaiveDate, end: NaiveDate) -> NormalizedPdfLine {
    NormalizedPdfLine {
        line_index: 0,
        payment_date: day(12, 1),
        invoice_number: "1".to_string(),
        fund_name: "CPAM".to_string(),
        patient_name: "DISCO ONE".to_string(),
        ssn: "1234567890123".to_string(),
        nature: "SF".to_string(),
        procedure_start_date: start,
        procedure_end_date: end,
        is_period: start != end,
        amount: 25_000,
    }
}

fn pdf(groups: Vec<Vec<NormalizedPdfLine>>) -> PdfParseResult {
    PdfParseResult {
        groups: groups
            .into_iter()
            .map(|lines| PdfProcedureGroup {
                fund_label: "CPAM".to_string(),
                fund_full_name: "CPAM".to_string(),
                payment_date: day(12, 1),
                total_amount: 25_000,
                is_read: true,
                is_total_valid: true,
                lines_total: 25_000,
                lines,
            })
            .collect(),
        unparsed_line_count: 0,
        unparsed_lines: vec![],
        unclosed_dates: None,
    }
}

#[test]
fn fpa_500_the_dates_of_a_pdf_go_from_its_first_start_to_its_last_end() {
    let read = pdf(vec![
        vec![line(day(4, 28), day(4, 28)), line(day(2, 6), day(2, 28))],
        vec![line(day(4, 2), day(5, 3))],
    ]);

    assert_eq!(
        PdfDateRange::of(&read),
        Some(PdfDateRange {
            start: day(2, 6),
            end: day(5, 3),
        })
    );
}

#[test]
fn pdm_061_only_a_line_with_too_many_procedures_blocks() {
    let pdf_line = || line(day(4, 28), day(4, 28));
    let result = ReconciliationResult {
        matches: vec![
            ReconciliationMatch::TooManyMatchIssue {
                pdf_line: pdf_line(),
                candidate_ids: vec!["a".to_string(), "b".to_string()],
            },
            ReconciliationMatch::NotFoundIssue {
                pdf_line: pdf_line(),
                nearby_candidates: vec![],
                refund_sources: LineRefundSources::default(),
                ssn_holder: None,
            },
            ReconciliationMatch::PerfectGroupMatch {
                pdf_line: pdf_line(),
                db_matches: vec![],
            },
        ],
    };

    assert_eq!(
        (result.issue_count(), result.blocking_issue_count()),
        (2, 1)
    );
}
