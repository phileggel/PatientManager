use super::*;
use crate::use_cases::fund_payment_report_pdf::request::{
    valid_request, CorrectionGroup, ReportGenerationRequest, UnreconciledColumns, UnreconciledRow,
    UnreconciledSection,
};

// ── FPR-013: pure function type-signature check ──────────────────────────

fn _assert_pure_fn_signature(req: &ReportGenerationRequest) -> Result<Vec<u8>, ReportPdfError> {
    render(req)
}

// ── basic PDF validity ────────────────────────────────────────────────────

#[test]
fn render_output_starts_with_pdf_magic_bytes() {
    let req = valid_request();
    let bytes = render(&req).expect("render must succeed");
    assert!(bytes.len() >= 4);
    assert_eq!(&bytes[..4], b"%PDF");
}

#[test]
fn render_output_is_larger_than_1kb() {
    let req = valid_request();
    let bytes = render(&req).expect("render must succeed");
    assert!(bytes.len() > 1024);
}

// ── FPR-021: pre-resolved title is honoured ──────────────────────────────

#[test]
fn render_succeeds_for_french_pre_resolved_request() {
    let req = valid_request();
    let bytes = render(&req).expect("render must succeed for the FR-resolved request");
    assert!(bytes.len() > 1024);
}

#[test]
fn render_succeeds_for_english_pre_resolved_request() {
    let req = ReportGenerationRequest {
        title: "Reconciliation Report".into(),
        continuation_title: "Reconciliation Report (continued)".into(),
        header_lines: vec![
            "Period: 04/01/2026 → 04/30/2026".into(),
            "Generated on: May 6, 2026, 4:42 PM".into(),
            "PDF file: statement.pdf".into(),
        ],
        unreconciled: UnreconciledSection::Empty {
            heading: "Unreconciled procedures".into(),
            empty_message: "All procedures in the period have been reconciled.".into(),
        },
        correction_section_heading: "Corrections applied".into(),
        correction_groups: vec![],
        left_out_section: None,
        reading_warnings_section: None,
        page_label: "Page".into(),
    };
    let bytes = render(&req).expect("render must succeed for the EN-resolved request");
    assert!(bytes.len() > 1024);
}

// ── FPR-031, FPR-033: populated section 1 ────────────────────────────────

#[test]
fn render_with_unreconciled_rows_includes_total_line() {
    let rows: Vec<UnreconciledRow> = (0..3)
        .map(|i| UnreconciledRow {
            date: "01/04/2026".into(),
            patient: format!("Patient {i}"),
            ssn: format!("{i:013}"),
            amount: "12,34 €".into(),
        })
        .collect();
    let req = ReportGenerationRequest {
        unreconciled: UnreconciledSection::Rows {
            heading: "Actes non rapprochés".into(),
            column_headers: UnreconciledColumns {
                date: "Date acte".into(),
                patient: "Patient".into(),
                ssn: "INS".into(),
                amount: "Montant facturé".into(),
            },
            rows,
            total_label: "Total".into(),
            total_value: "37,02 €".into(),
        },
        ..valid_request()
    };
    let text = emitted_text(&req);
    for needle in ["Patient 0", "Patient 2", "Total", "37,02 €"] {
        assert!(
            text.iter().any(|s| s.contains(needle)),
            "'{needle}' not drawn: {text:?}"
        );
    }
}

// ── FPR-022: multi-page document ─────────────────────────────────────────

#[test]
fn render_30_unreconciled_rows_produces_multipage_pdf() {
    let rows: Vec<UnreconciledRow> = (0..30)
        .map(|i| UnreconciledRow {
            date: "15/04/2026".into(),
            patient: format!("Patient {i}"),
            ssn: format!("{i:013}"),
            amount: "1,23 €".into(),
        })
        .collect();
    let req = ReportGenerationRequest {
        unreconciled: UnreconciledSection::Rows {
            heading: "Actes non rapprochés".into(),
            column_headers: UnreconciledColumns {
                date: "Date".into(),
                patient: "Patient".into(),
                ssn: "INS".into(),
                amount: "Montant".into(),
            },
            rows,
            total_label: "Total".into(),
            total_value: "36,90 €".into(),
        },
        ..valid_request()
    };
    let bytes = render(&req).expect("render with 30 rows must succeed");
    let doc = lopdf::Document::load_mem(&bytes).expect("output must be a parseable PDF");
    let page_count = doc.get_pages().len();
    assert!(
        page_count >= 2,
        "expected at least 2 pages for 30 rows, found {page_count}"
    );
}

// ── FPR-040, FPR-041, FPR-042: section 2 with multiple groups ────────────

#[test]
fn render_with_correction_groups_succeeds() {
    let req = ReportGenerationRequest {
        correction_groups: vec![
            CorrectionGroup {
                title: "Montants contestés".into(),
                rows: vec![
                    "Alice Dupont | 01/04/2026 | 70,00 € → 60,00 €".into(),
                    "Bob Martin | 02/04/2026 | 90,00 € → 80,00 €".into(),
                ],
            },
            CorrectionGroup {
                title: "Corrections de montant".into(),
                rows: vec!["Claire Petit | 03/04/2026 | 50,00 € → 48,00 €".into()],
            },
        ],
        ..valid_request()
    };
    let text = emitted_text(&req);
    for needle in [
        "Montants contestés",
        "Bob Martin | 02/04/2026 | 90,00 € → 80,00 €",
        "Corrections de montant",
        "Claire Petit | 03/04/2026 | 50,00 € → 48,00 €",
    ] {
        assert!(
            text.iter().any(|s| s == needle),
            "'{needle}' not drawn: {text:?}"
        );
    }
}

// ── FPR-040: empty groups omit the section entirely ──────────────────────

#[test]
fn render_omits_correction_section_when_groups_are_empty() {
    let req = ReportGenerationRequest {
        correction_section_heading: "CORRSECMARK".into(),
        correction_groups: vec![],
        ..valid_request()
    };
    let text = emitted_text(&req);
    assert!(
        !text.iter().any(|s| s.contains("CORRSECMARK")),
        "no correction means no section 2 heading (FPR-040), emitted: {text:?}"
    );
}

// ── FPR-032: the empty state replaces the table and its total ────────────

#[test]
fn render_empty_unreconciled_section_shows_its_message_and_no_table() {
    const TABLE: [&str; 6] = [
        "COLDMARK", "COLPMARK", "COLSMARK", "COLAMARK", "TOTLMARK", "TOTVMARK",
    ];
    let empty = emitted_text(&ReportGenerationRequest {
        unreconciled: UnreconciledSection::Empty {
            heading: "UNRECHEADMARK".into(),
            empty_message: "EMPTYMSGMARK".into(),
        },
        ..valid_request()
    });
    let rows = emitted_text(&ReportGenerationRequest {
        unreconciled: UnreconciledSection::Rows {
            heading: "UNRECHEADMARK".into(),
            column_headers: UnreconciledColumns {
                date: TABLE[0].into(),
                patient: TABLE[1].into(),
                ssn: TABLE[2].into(),
                amount: TABLE[3].into(),
            },
            rows: vec![],
            total_label: TABLE[4].into(),
            total_value: TABLE[5].into(),
        },
        ..valid_request()
    });

    // The same page, its table and total taken out, the message put in.
    let without_message: Vec<&String> = empty.iter().filter(|s| *s != "EMPTYMSGMARK").collect();
    let without_table: Vec<&String> = rows
        .iter()
        .filter(|s| !TABLE.iter().any(|m| s.contains(m)))
        .collect();
    assert!(
        empty.iter().any(|s| s == "EMPTYMSGMARK"),
        "emitted: {empty:?}"
    );
    assert_eq!(without_message, without_table);
}

// ── Content correctness — every supplied string is emitted ──────────────
//
// FPR-013, FPR-020, FPR-022, FPR-031, FPR-033, FPR-040, FPR-041, FPR-042
// — the backend echoes pre-resolved strings unchanged into the PDF text
// stream. Without this test, a refactor that silently drops a field (e.g.
// forgets to render `total_value` or `correction_section_heading`) would
// still pass the byte-count smoke tests.
//
// The assertion runs against the pre-serialisation `Op` tree because:
// - printpdf's own deserializer rebuilds `Op::ShowText` with glyph IDs,
//   not the original `String`s.
// - `lopdf` could not parse printpdf's ToUnicode CMaps when this was written.
// The hairy CMap + glyph-ID encoding is delegated to printpdf; we verify
// only that our renderer pipeline emits the right strings into the right
// pages.

fn collect_text_ops(pages: &[PdfPage]) -> Vec<Vec<String>> {
    pages
        .iter()
        .map(|p| {
            let mut out = Vec::new();
            for op in &p.ops {
                if let Op::ShowText { items } = op {
                    for item in items {
                        if let TextItem::Text(s) = item {
                            out.push(s.clone());
                        }
                    }
                }
            }
            out
        })
        .collect()
}

/// Every string a request's pages draw, in order.
fn emitted_text(req: &ReportGenerationRequest) -> Vec<String> {
    let pages = build_pages_for_test(req).expect("build must succeed");
    collect_text_ops(&pages).concat()
}

#[test]
fn render_emits_every_supplied_string() {
    let req = ReportGenerationRequest {
        title: "TITLEMARK".into(),
        continuation_title: "CONTMARK".into(),
        header_lines: vec!["HDRONEMARK".into(), "HDRTWOMARK".into()],
        unreconciled: UnreconciledSection::Rows {
            heading: "UNRECHEADMARK".into(),
            column_headers: UnreconciledColumns {
                date: "COLDATEMARK".into(),
                patient: "COLPATMARK".into(),
                ssn: "COLSSNMARK".into(),
                amount: "COLAMTMARK".into(),
            },
            rows: vec![UnreconciledRow {
                date: "ROWDATEMARK".into(),
                patient: "ROWPATMARK".into(),
                ssn: "ROWSSNMARK".into(),
                amount: "ROWAMTMARK".into(),
            }],
            total_label: "TOTLABELMARK".into(),
            total_value: "TOTVALMARK".into(),
        },
        correction_section_heading: "CORRSECMARK".into(),
        correction_groups: vec![CorrectionGroup {
            title: "GROUPTITLEMARK".into(),
            rows: vec!["GROUPROWMARK".into()],
        }],
        left_out_section: None,
        reading_warnings_section: None,
        page_label: "PAGELABELMARK".into(),
    };

    let pages = build_pages_for_test(&req).expect("build must succeed");
    let per_page_text = collect_text_ops(&pages);
    let combined: Vec<&str> = per_page_text
        .iter()
        .flat_map(|p| p.iter().map(String::as_str))
        .collect();
    let combined_str = combined.join("\n");

    for needle in [
        "TITLEMARK",
        "HDRONEMARK",
        "HDRTWOMARK",
        "UNRECHEADMARK",
        "COLDATEMARK",
        "COLPATMARK",
        "COLSSNMARK",
        "COLAMTMARK",
        "ROWDATEMARK",
        "ROWPATMARK",
        "ROWSSNMARK",
        "ROWAMTMARK",
        "TOTLABELMARK",
        "TOTVALMARK",
        "CORRSECMARK",
        "GROUPTITLEMARK",
        "GROUPROWMARK",
        // FPR-022 — page-number label + "{n} / {total}" assembled in finish_pages
        "PAGELABELMARK 1 / 1",
    ] {
        assert!(
            combined.iter().any(|s| s.contains(needle)),
            "renderer must emit a text op containing '{needle}'\n\nemitted:\n{combined_str}"
        );
    }
}

// ── FPR-022 — continuation breadcrumb + page numbering on multi-page ─────

#[test]
fn render_multipage_emits_continuation_title_and_page_numbers() {
    let rows: Vec<UnreconciledRow> = (0..30)
        .map(|i| UnreconciledRow {
            date: "01/01/2026".into(),
            patient: format!("ROWPAT{i:02}"),
            ssn: format!("{i:013}"),
            amount: "1,00 €".into(),
        })
        .collect();
    let req = ReportGenerationRequest {
        title: "TITLEMARK".into(),
        continuation_title: "CONTMARK".into(),
        page_label: "PAGELABELMARK".into(),
        unreconciled: UnreconciledSection::Rows {
            heading: "UNRECHEADMARK".into(),
            column_headers: UnreconciledColumns {
                date: "Date".into(),
                patient: "Patient".into(),
                ssn: "SSN".into(),
                amount: "Amount".into(),
            },
            rows,
            total_label: "Total".into(),
            total_value: "30,00 €".into(),
        },
        ..valid_request()
    };
    let pages = build_pages_for_test(&req).expect("build must succeed");
    assert!(pages.len() >= 2, "expected ≥ 2 pages, got {}", pages.len());
    let total = pages.len();
    let per_page_text = collect_text_ops(&pages);
    let page1 = &per_page_text[0];
    let page2 = &per_page_text[1];

    // Title appears on page 1 but not on subsequent pages; continuation
    // breadcrumb is the inverse. 'CONTMARK' is not a substring of
    // 'TITLEMARK', so the bidirectional check is unambiguous.
    assert!(
        page1.iter().any(|s| s.contains("TITLEMARK")),
        "page 1 must emit the title marker, got: {page1:?}"
    );
    assert!(
        !page1.iter().any(|s| s.contains("CONTMARK")),
        "page 1 must NOT emit the continuation marker, got: {page1:?}"
    );
    assert!(
        page2.iter().any(|s| s.contains("CONTMARK")),
        "page 2 must emit the continuation marker, got: {page2:?}"
    );

    // FPR-022 — page-number footer renders as `"{page_label} {n} / {total}"`
    let expected_page1 = format!("PAGELABELMARK 1 / {total}");
    let expected_page2 = format!("PAGELABELMARK 2 / {total}");
    assert!(
        page1.iter().any(|s| s == &expected_page1),
        "page 1 footer must equal '{expected_page1}', got: {page1:?}"
    );
    assert!(
        page2.iter().any(|s| s == &expected_page2),
        "page 2 footer must equal '{expected_page2}', got: {page2:?}"
    );
}

// ── FPR-060, FPR-061 — Section 4, what the bordereau did not let read (#662) ──

fn reading_warnings_request() -> ReportGenerationRequest {
    ReportGenerationRequest {
        reading_warnings_section: Some(NoteSection {
            heading: "READHEADMARK".into(),
            note: "READNOTEMARK".into(),
            rows: vec!["MGEN 075 · 14/11/2026 · 184,50 € · 161,50 €".into()],
        }),
        ..left_out_request()
    }
}

#[test]
fn test_662_fpr_060_what_was_not_read_is_listed_after_section_3() {
    let pages = build_pages_for_test(&reading_warnings_request()).expect("build must succeed");
    let text: Vec<String> = collect_text_ops(&pages).into_iter().flatten().collect();
    let at = |needle: &str| {
        text.iter()
            .position(|s| s == needle)
            .unwrap_or_else(|| panic!("'{needle}' not emitted in {text:?}"))
    };

    let heading = at("READHEADMARK");
    let row = at("MGEN 075 · 14/11/2026 · 184,50 € · 161,50 €");
    let note = at("READNOTEMARK");
    assert!(
        at("LEFTOUTNOTEMARK") < heading,
        "Section 4 follows Section 3"
    );
    assert!(heading < row && row < note, "{text:?}");
}

#[test]
fn test_662_fpr_061_everything_read_omits_section_4() {
    let pages = build_pages_for_test(&left_out_request()).expect("build must succeed");
    let text: Vec<String> = collect_text_ops(&pages).into_iter().flatten().collect();

    assert!(!text.iter().any(|s| s.contains("READ")), "{text:?}");
}

// ── FPR-050, FPR-051 — Section 3, the groups left out (#595) ────────────

fn left_out_request() -> ReportGenerationRequest {
    ReportGenerationRequest {
        left_out_section: Some(NoteSection {
            heading: "LEFTOUTHEADMARK".into(),
            note: "LEFTOUTNOTEMARK".into(),
            rows: vec![
                "CPAM 75 · 12/03/2026 · -76,80 €".into(),
                "MSA · 14/03/2026 · 0,00 €".into(),
            ],
        }),
        ..valid_request()
    }
}

#[test]
fn test_595_the_groups_left_out_are_listed_last_in_the_order_of_the_pdf() {
    let pages = build_pages_for_test(&left_out_request()).expect("build must succeed");
    let text: Vec<String> = collect_text_ops(&pages).into_iter().flatten().collect();
    let at = |needle: &str| {
        text.iter()
            .position(|s| s == needle)
            .unwrap_or_else(|| panic!("'{needle}' not emitted in {text:?}"))
    };

    let heading = at("LEFTOUTHEADMARK");
    let first = at("CPAM 75 · 12/03/2026 · -76,80 €");
    let second = at("MSA · 14/03/2026 · 0,00 €");
    let note = at("LEFTOUTNOTEMARK");
    assert!(
        at("Actes non rapprochés") < heading,
        "Section 3 follows Section 1"
    );
    assert!(
        heading < first && first < second && second < note,
        "{text:?}"
    );
}

#[test]
fn test_595_section_3_follows_the_corrections_when_there_are_some() {
    let req = ReportGenerationRequest {
        correction_groups: vec![CorrectionGroup {
            title: "Corrections de montant".into(),
            rows: vec!["CORRROWMARK".into()],
        }],
        ..left_out_request()
    };
    let pages = build_pages_for_test(&req).expect("build must succeed");
    let text: Vec<String> = collect_text_ops(&pages).into_iter().flatten().collect();
    let at = |needle: &str| {
        text.iter()
            .position(|s| s == needle)
            .unwrap_or_else(|| panic!("'{needle}' not drawn: {text:?}"))
    };

    assert!(at("CORRROWMARK") < at("LEFTOUTHEADMARK"), "{text:?}");
}

#[test]
fn test_595_no_group_left_out_omits_section_3() {
    let pages = build_pages_for_test(&valid_request()).expect("build must succeed");
    let text: Vec<String> = collect_text_ops(&pages).into_iter().flatten().collect();
    let with = build_pages_for_test(&left_out_request()).expect("build must succeed");
    let with_text: Vec<String> = collect_text_ops(&with).into_iter().flatten().collect();

    assert_eq!(
        with_text.len(),
        text.len() + 4,
        "heading, two rows and the note"
    );
    assert!(!text.iter().any(|s| s.contains("LEFTOUT")));
}

#[test]
fn test_595_a_long_note_wraps_at_spaces() {
    let note = "Leur total est négatif ou nul : la caisse reprend une somme. L'import n'enregistre pas ces montants ; notez-les.";

    let lines = wrap_words(note, NOTE_LINE_CHARS);

    assert!(lines.len() > 1, "{lines:?}");
    assert!(lines.iter().all(|l| l.chars().count() <= NOTE_LINE_CHARS));
    assert_eq!(lines.join(" "), note);
}
