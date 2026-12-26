use std::collections::{HashMap, HashSet};

use super::*;
use crate::shared::domain::folded_text::fold;
use crate::use_cases::fund_payment_reconciliation::parsing::pdf_parser::parse_pdf_text;
use crate::use_cases::fund_payment_reconciliation::PdfParseResult;

const CLAIRE: &str =
    "02/05/2025 1001 CPAM n° 931 CLAIRE MARTIN 2000000000001 SF 28/04/2025 38,40 €";
const CLAIRE_AGAIN: &str =
    "02/05/2025 1001 CPAM n° 931 Claire MARTIN 2000000000001 SF 30/04/2025 25,60 €";
const EMMA: &str =
    "02/05/2025 1002 CPAM n° 931 EMMA D'ARC-VASSÉ 2000000000002 SF 28/04/2025 au 30/04/2025 1 238,40 €";
const TOTAL: &str = "Total réglé le 02/05/2025 par la Caisse (n° 931) 1 302,40 €";
const SHORT_SSN: &str = "02/05/2025 1003 CPAM n° 931 EMMA BERNARD 2001 sf 28/04/2025 38,40 €";

/// Each draw differs (ASC-014): a rule on them is checked on many copies.
const DRAWS: usize = 15;

fn statement(pages: &[&[&str]]) -> PagedText {
    let mut text = String::new();
    let mut page_starts = Vec::new();
    for page in pages {
        page_starts.push(text.len());
        for line in *page {
            // The extraction puts blank lines between the lines.
            text.push_str(&format!("\n\n{line}"));
        }
    }
    PagedText { text, page_starts }
}

fn one_page(lines: &[&str]) -> PagedText {
    statement(&[lines])
}

fn copied(statement: &PagedText) -> CopiedStatement {
    copy_statement(statement, &KnownData::default()).expect("a copy")
}

fn texts(copy: &CopiedStatement) -> Vec<&str> {
    copy.lines.iter().map(|line| line.text.as_str()).collect()
}

fn joined(copy: &CopiedStatement) -> String {
    texts(copy).join("\n")
}

/// The words between the invoice number and the act of a payment line.
fn word(text: &str, position: usize) -> &str {
    text.split(' ').nth(position).expect("a word")
}

fn shape(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            c if c.is_uppercase() => 'A',
            c if c.is_alphabetic() => 'a',
            c if c.is_ascii_digit() => '9',
            other => other,
        })
        .collect()
}

#[test]
fn asc_010_names_and_numbers_are_replaced_dates_act_and_amount_kept() {
    for _ in 0..DRAWS {
        let copy = copied(&one_page(&[CLAIRE, TOTAL]));
        let line = texts(&copy)[0];
        for real in ["1001", "931", "CLAIRE", "MARTIN", "2000000000001"] {
            assert!(line.split(' ').all(|word| word != real), "{real} in {line}");
        }
        assert!(line.starts_with("02/05/2025 "), "{line}");
        assert!(line.ends_with(" SF 28/04/2025 38,40 €"), "{line}");
    }
}

#[test]
fn asc_015_the_fund_of_a_total_line_is_replaced_with_its_number() {
    let copy = copied(&one_page(&[
        CLAIRE,
        "Total réglé le 02/05/2025 par MUTUELLE TARVANE (n° 931) 38,40 €",
    ]));
    let line = texts(&copy)[1];
    assert!(
        line.starts_with("Total réglé le 02/05/2025 par MUTUELLE "),
        "{line}"
    );
    assert!(line.ends_with(") 38,40 €"), "{line}");
    assert!(!line.contains("TARVANE") && !line.contains("931"), "{line}");
}

#[test]
fn asc_016_the_words_that_name_no_fund_are_kept_whatever_their_case() {
    let copy = copied(&one_page(&[
        "02/05/2025 1001 Cpam N° 931 LA CLAIRE 2000000000001 SF 28/04/2025 38,40 €",
        "Total réglé le 02/05/2025 par la CAISSE mutuelle (n° 931) 38,40 €",
    ]));
    let lines = texts(&copy);
    assert!(lines[0].contains(" Cpam N° "), "{}", lines[0]);
    // `LA` is not before `Caisse`: it is a name.
    assert_ne!(word(lines[0], 5), "LA");
    assert!(
        lines[1].contains(" par la CAISSE mutuelle (n° "),
        "{}",
        lines[1]
    );
}

#[test]
fn asc_016_no_replacement_is_a_kept_word() {
    // One- and two-letter names, drawn many times: `n` and `la` would come out.
    for _ in 0..DRAWS * 5 {
        let copy = copied(&one_page(&[
            "02/05/2025 1001 CPAM n° 931 B C D E F G H I J K LE LU LI 2000000000001 SF 28/04/2025 38,40 €",
        ]));
        let line = texts(&copy)[0];
        for position in 5..18 {
            let drawn = word(line, position).to_lowercase();
            assert!(drawn != "n" && drawn != "la", "{line}");
        }
    }
}

#[test]
fn asc_011_a_same_value_has_one_replacement_and_two_never_share_it() {
    for _ in 0..DRAWS {
        let copy = copied(&one_page(&[CLAIRE, CLAIRE_AGAIN, EMMA, TOTAL]));
        let lines = texts(&copy);
        for position in [1, 4, 6, 7] {
            assert_eq!(word(lines[0], position), word(lines[1], position));
        }
        assert_eq!(
            word(lines[0], 5).to_lowercase(),
            word(lines[1], 5).to_lowercase()
        );
        for position in [1, 5, 7] {
            assert_ne!(word(lines[0], position), word(lines[2], position));
        }
        assert!(lines[3].contains(&format!("(n° {})", word(lines[0], 4))));
    }
}

#[test]
fn asc_011_every_digit_and_most_letters_can_be_replaced_without_sharing() {
    // Ten numbers of one digit: a careless draw ends with one that has only itself left.
    let names = "0 1 2 3 4 5 6 7 8 9 A B C D E F G H I J K L M N O P";
    let line = format!("02/05/2025 1001 CPAM n° 931 {names} 2000000000001 SF 28/04/2025 38,40 €");
    for _ in 0..DRAWS {
        let copy = copied(&one_page(&[&line]));
        let drawn: Vec<&str> = texts(&copy)[0].split(' ').skip(5).take(26).collect();
        let distinct: HashSet<&&str> = drawn.iter().collect();
        assert_eq!(distinct.len(), 26, "{drawn:?}");
        // ASC-013 — never its own replacement.
        assert!(drawn.iter().zip(names.split(' ')).all(|(a, b)| *a != b));
    }
}

#[test]
fn asc_011_accents_and_case_alone_differ_between_two_spellings() {
    for _ in 0..DRAWS {
        let copy = copied(&one_page(&[
            "02/05/2025 1001 CPAM n° 931 HÉLÈNE MARTIN 2000000000001 SF 28/04/2025 38,40 €",
            "02/05/2025 1001 CPAM n° 931 Helene MARTIN 2000000000001 SF 29/04/2025 38,40 €",
        ]));
        let lines = texts(&copy);
        let (accented, plain) = (word(lines[0], 5), word(lines[1], 5));
        assert_eq!(fold(accented), fold(plain));
        assert_ne!(fold(accented), "helene");
    }
}

#[test]
fn asc_012_a_replacement_keeps_the_shape() {
    for _ in 0..DRAWS {
        let real = "02/05/2025 1002 CPAM n° 931 Éloïse d'Arc-Vassé FRANÇOIS 2000000000002 SF 28/04/2025 38,40 €";
        let copy = copied(&one_page(&[real]));
        let line = texts(&copy)[0];
        assert_eq!(shape(line), shape(real));
        let marks = |text: &str| -> Vec<bool> {
            text.chars()
                .map(|c| fold(&c.to_string()) != c.to_lowercase().to_string())
                .collect()
        };
        assert_eq!(marks(line), marks(real), "{line}");
    }
}

#[test]
fn asc_013_no_replacement_is_a_name_an_ssn_or_a_fund_number_already_known() {
    // Every number of three digits but a few is a fund of the database.
    let free = ["931", "000", "111", "222", "333"];
    let known = KnownData {
        patient_names: vec!["ZED MARTIN".to_string()],
        ssns: Vec::new(),
        fund_identifiers: (0..1000)
            .map(|n| format!("{n:03}"))
            .filter(|n| !free.contains(&n.as_str()))
            .collect(),
    };
    for _ in 0..DRAWS {
        let copy = copy_statement(&one_page(&[CLAIRE, TOTAL]), &known).expect("a copy");
        let number = word(texts(&copy)[0], 4).to_string();
        assert!(free[1..].contains(&number.as_str()), "{number}");
    }
}

#[test]
fn asc_013_no_replacement_is_a_known_ssn_or_a_value_the_statement_holds() {
    // Every other number of three digits is an SSN of the database, or a number of a
    // masked line; only 000 can be drawn for 931.
    let (as_ssns, in_header): (Vec<u32>, Vec<u32>) =
        (1..1000).filter(|n| *n != 931).partition(|n| n % 2 == 0);
    let written = |numbers: Vec<u32>| numbers.into_iter().map(|n| format!("{n:03}"));
    let known = KnownData {
        ssns: written(as_ssns).collect(),
        ..KnownData::default()
    };
    let header = written(in_header).collect::<Vec<_>>().join(" ");
    let copy = copy_statement(&one_page(&[&header, CLAIRE]), &known).expect("a copy");
    assert_eq!(word(texts(&copy)[1], 4), "000");
}

#[test]
fn asc_013_no_replacement_is_a_word_of_a_known_patient() {
    // Every word of two letters but two is a patient's: only these can be drawn.
    let letters = 'a'..='z';
    let patient_names = letters
        .clone()
        .flat_map(|a| ('a'..='z').map(move |b| format!("{a}{b}")))
        .filter(|name| !["zo", "xu", "li"].contains(&name.as_str()))
        .collect();
    let known = KnownData {
        patient_names,
        ..KnownData::default()
    };
    for _ in 0..DRAWS {
        let copy = copy_statement(
            &one_page(&[
                "02/05/2025 1001 CPAM n° 931 LI MARTIN 2000000000001 SF 28/04/2025 38,40 €",
            ]),
            &known,
        )
        .expect("a copy");
        let drawn = word(texts(&copy)[0], 5).to_string();
        assert!(["ZO", "XU"].contains(&drawn.as_str()), "{drawn}");
    }
}

#[test]
fn asc_014_two_copies_draw_different_replacements() {
    let statement = one_page(&[CLAIRE, EMMA, TOTAL]);
    assert_ne!(joined(&copied(&statement)), joined(&copied(&statement)));
}

#[test]
fn asc_020_what_is_no_payment_line_and_no_total_line_is_masked() {
    let copy = copied(&one_page(&["Éva BERNARD, 12 rue du Pré", CLAIRE, TOTAL]));
    let header = &copy.lines[0];
    assert_eq!(header.text, "XXX XXXXXXX, 99 XXX XX XXX");
    assert!(header.is_masked && !header.is_unread);
}

#[test]
fn asc_s2_a_line_not_recognised_is_masked_and_listed_with_its_place() {
    let copy = copied(&statement(&[
        &["Relevé", CLAIRE],
        &["Relevé", EMMA, SHORT_SSN, TOTAL],
    ]));
    let unread: Vec<&CopyLine> = copy.unread().collect();
    assert_eq!(unread.len(), 1);
    assert_eq!((unread[0].page, unread[0].line), (2, 3));
    assert_eq!(
        unread[0].text,
        "99/99/9999 9999 XXXX X° 999 XXXX XXXXXXX 9999 XX 99/99/9999 99,99 €"
    );
    assert_eq!((copy.page_count, copy.read_count), (2, 2));
}

#[test]
fn asc_021_a_payment_line_no_total_closes_is_listed_as_the_copy_holds_it() {
    let copy = copied(&one_page(&[CLAIRE, TOTAL, EMMA]));
    let unread: Vec<&CopyLine> = copy.unread().collect();
    assert_eq!(unread.len(), 1);
    assert!(!unread[0].is_masked);
    assert_eq!(unread[0].text, copy.lines[2].text);
    assert!(unread[0]
        .text
        .ends_with("SF 28/04/2025 au 30/04/2025 1 238,40 €"));
    // ASC-023 — it is not counted among the lines read.
    assert_eq!(copy.read_count, 1);
}

#[test]
fn asc_s5_an_amount_that_may_hide_a_number_masks_its_line() {
    let hidden = [
        "Total réglé le 02/05/2025 par CPAM 931 120,00 €",
        "Total réglé le 02/05/2025 par CPAM 931 -931 120,00 €",
        "Total réglé le 02/05/2025 par CPAM 931 20,00 €",
        "Total réglé le 02/05/2025 par CPAM 9310 120,00 €",
        "Total réglé le 02/05/2025 par CPAM 093 120,00 €",
        "Total réglé le 02/05/2025 par CPAM -093 120,00 €",
        "02/05/2025 1001 CPAM CLAIRE 2000000000001 SF 28/04/2025 100 000,00 €",
        "02/05/2025 1001 CPAM CLAIRE 2000000000001 SF 28/04/2025 9 31 120,00 €",
        "02/05/2025 1001 CPAM CLAIRE 2000000000001 SF 28/04/2025 12  120,00 €",
    ];
    for line in hidden {
        let copy = copied(&one_page(&[CLAIRE, line]));
        let masked = &copy.lines[1];
        assert!(masked.is_masked && masked.is_unread, "{line}");
        assert_eq!(copy.unread().filter(|unread| unread.is_masked).count(), 1);
        assert!(!masked.text.contains("93"), "{}", masked.text);
    }
}

#[test]
fn asc_022_an_amount_well_written_below_100_000_is_kept() {
    for amount in ["99 999,99", "-1 238,40", "1238,40", "0,00", "-38,40"] {
        let line = format!("02/05/2025 1001 CPAM CLAIRE 2000000000001 SF 28/04/2025 {amount} €");
        let copy = copied(&one_page(&[&line]));
        assert!(!copy.lines[0].is_masked, "{amount}");
        assert!(copy.lines[0].text.ends_with(&format!(" {amount} €")));
    }
}

#[test]
fn asc_s4_a_statement_with_nothing_to_copy_is_refused() {
    let refused = copy_statement(
        &one_page(&["Madame,", "Votre dossier est complet."]),
        &KnownData::default(),
    );
    assert_eq!(refused, Err(StatementCopyError::NothingToCopy));
}

#[test]
fn asc_031_unread_lines_alone_are_worth_a_copy() {
    assert_eq!(copied(&one_page(&[SHORT_SSN])).unread().count(), 1);
}

/// The real and the copied value of each name or number are paired one to one.
fn assert_one_to_one(pairs: impl Iterator<Item = (String, String)>) {
    let mut forward = HashMap::new();
    let mut back = HashMap::new();
    for (real, copy) in pairs {
        assert_eq!(forward.entry(real.clone()).or_insert(copy.clone()), &copy);
        assert_eq!(back.entry(copy).or_insert(real.clone()), &real);
    }
}

fn names(result: &PdfParseResult) -> impl Iterator<Item = String> + '_ {
    result.groups.iter().flat_map(|group| {
        (group.lines.iter())
            .flat_map(|line| {
                [
                    format!("invoice {}", line.invoice_number),
                    format!("fund {}", line.fund_name),
                    format!("patient {}", line.patient_name),
                    format!("ssn {}", line.ssn),
                ]
            })
            .chain([format!("label {}", group.fund_label)])
    })
}

#[test]
fn asc_040_the_copy_reads_as_the_statement() {
    let statement = statement(&[
        &[
            "CPAM, relevé du 02/05/2025 au 30/05/2025",
            CLAIRE,
            CLAIRE_AGAIN,
            EMMA,
            TOTAL,
        ],
        &[
            // A fund with no number, spelled in two ways.
            "03/05/2025 1003 MUTUELLE GÉNÉRALE PAUL ROUX 2000000000003 SF 28/04/2025 38,40 €",
            "03/05/2025 1003 Mutuelle Generale PAUL ROUX 2000000000003 SF 29/04/2025 -38,40 €",
            "Total réglé le 03/05/2025 par MUTUELLE GÉNÉRALE 38,40 €",
            // A group whose names cannot be told apart.
            "04/05/2025 1004 MGEN PAUL ROUX 2000000000003 SF 28/04/2025 10,00 €",
            "Total réglé le 04/05/2025 par la Mutuelle 10,00 €",
            // Two funds under one total.
            "05/05/2025 1005 CPAM n° 931 PAUL ROUX 2000000000003 SF 28/04/2025 10,00 €",
            "05/05/2025 1005 CPAM n° 932 PAUL ROUX 2000000000003 SF 28/04/2025 10,00 €",
            "Total réglé le 05/05/2025 par la Caisse 20,00 €",
            // A date that does not exist, a line not recognised, one no total closes; the
            // heading of the first page looks like a payment line too.
            "05/05/2025 1005 CPAM n° 931 PAUL ROUX 2000000000003 SF 31/02/2025 10,00 €",
            SHORT_SSN,
            CLAIRE,
        ],
    ]);
    let real = parse_pdf_text(&statement.text);
    assert_eq!((real.groups.len(), real.unparsed_line_count), (4, 4));

    for _ in 0..DRAWS {
        let copy = parse_pdf_text(&joined(&copied(&statement)));

        assert_eq!(copy.unparsed_line_count, real.unparsed_line_count);
        assert_eq!(copy.unclosed_dates, real.unclosed_dates);
        assert_eq!(copy.groups.len(), real.groups.len());
        for (copy, real) in copy.groups.iter().zip(&real.groups) {
            assert_eq!(copy.payment_date, real.payment_date);
            assert_eq!(copy.total_amount, real.total_amount);
            assert_eq!(copy.is_read, real.is_read);
            assert_eq!(copy.is_total_valid, real.is_total_valid);
            assert_eq!(copy.lines.len(), real.lines.len());
            for (copy, real) in copy.lines.iter().zip(&real.lines) {
                assert_eq!(copy.payment_date, real.payment_date);
                assert_eq!(copy.procedure_start_date, real.procedure_start_date);
                assert_eq!(copy.procedure_end_date, real.procedure_end_date);
                assert_eq!((&copy.nature, copy.amount), (&real.nature, real.amount));
            }
        }
        assert_one_to_one(names(&real).zip(names(&copy)));
    }
}
