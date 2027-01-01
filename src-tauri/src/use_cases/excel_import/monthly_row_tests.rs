use super::*;

fn s(v: &str) -> calamine::Data {
    calamine::Data::String(v.to_string())
}

// --- ColIdx::from_header_row ---

/// A monthly sheet's header, and a row of it: CODE, NOM, NOM SECU, CAISSE,
/// ADRESSE, TARIF, DATE, ENVOI, T, REMBSE.
fn monthly_row(name: &str, amount: &str, date: &str, rembse: &str) -> Vec<calamine::Data> {
    vec![
        s("1234567890123"),
        s(name),
        s(""),
        s(""),
        s(""),
        s(amount),
        s(date),
        s(""),
        s(""),
        s(rembse),
    ]
}

/// Parses one row against Marie Dupont's patient sheet; returns it and the report.
fn parse_row(row: &[calamine::Data]) -> (Option<ExcelProcedure>, Vec<SkippedRow>) {
    let by_ssn = HashMap::from([("1234567890123".to_string(), "p-1".to_string())]);
    let by_name = HashMap::from([("marie dupont".to_string(), "p-1".to_string())]);
    parse_row_full(row, &by_ssn, &by_name, &HashMap::new())
}

/// Parses one row against the given lookups.
fn parse_row_full(
    row: &[calamine::Data],
    by_ssn: &HashMap<String, String>,
    by_name: &HashMap<String, String>,
    without_ssn: &HashMap<String, String>,
) -> (Option<ExcelProcedure>, Vec<SkippedRow>) {
    let header: Vec<calamine::Data> = [
        "CODE", "NOM", "NOM SECU", "CAISSE", "ADRESSE", "TARIF", "DATE", "ENVOI", "T", "REMBSE",
    ]
    .iter()
    .map(|h| s(h))
    .collect();
    let idx = ColIdx::from_header_row(&header).expect("header");
    let lookups = RowLookups {
        patient_by_ssn: by_ssn,
        patient_by_name: by_name,
        patient_without_ssn_by_name: without_ssn,
        funds: &[],
    };
    let mut issues = ParsingIssues {
        skipped_rows: vec![],
        missing_sheets: vec![],
        unread_sheets: vec![],
    };
    let procedure = procedure_from_row(row, &idx, "Jan", 4, &lookups, &mut issues);
    (procedure, issues.skipped_rows)
}

#[test]
fn test_621_exi_020_a_row_with_an_empty_date_is_reported() {
    let (procedure, skipped) = parse_row(&monthly_row("Marie Dupont", "50", "", ""));

    assert!(procedure.is_none());
    assert_eq!(
        skipped,
        vec![SkippedRow {
            sheet: "Jan".to_string(),
            row_number: 4,
            patient_name: Some("Marie Dupont".to_string()),
            reason: SkipReason::MissingDate,
        }]
    );
}

#[test]
fn exi_030_a_procedure_row_ssn_typed_with_spaces_finds_its_patient() {
    // A name the patient sheet does not hold, so only the SSN can match.
    let mut row = monthly_row("Paul Inconnu", "50", "15/01/2026", "");
    row[0] = s("1 23\u{a0}45 67 890 123");

    let (procedure, skipped) = parse_row(&row);

    assert_eq!(skipped, vec![]);
    let procedure = procedure.expect("parsed");
    assert_eq!(procedure.patient_temp_id, "p-1");
}

#[test]
fn exi_032_a_row_ssn_no_patient_holds_goes_to_a_patient_without_ssn_by_name() {
    let by_ssn = HashMap::new();
    let by_name = HashMap::from([("marie dupont".to_string(), "p-2".to_string())]);
    for code in ["9876543210987", "9 87 65 43 210 987"] {
        let mut row = monthly_row("Marie Dupont", "50", "15/01/2026", "");
        row[0] = s(code);

        let (procedure, skipped) = parse_row_full(&row, &by_ssn, &by_name, &by_name);

        assert_eq!(skipped, vec![], "{code}");
        let procedure = procedure.expect("parsed");
        assert_eq!(procedure.patient_temp_id, "p-2");
    }
}

#[test]
fn exi_032_a_patient_of_the_same_name_with_an_ssn_does_not_hide_the_one_without() {
    // Two parsed "Marie Dupont": p-1 holds an SSN and was read last, so the
    // name map names it; p-2 has none.
    let by_ssn = HashMap::from([("1234567890123".to_string(), "p-1".to_string())]);
    let by_name = HashMap::from([("marie dupont".to_string(), "p-1".to_string())]);
    let without_ssn = HashMap::from([("marie dupont".to_string(), "p-2".to_string())]);
    let mut row = monthly_row("Marie Dupont", "50", "15/01/2026", "");
    row[0] = s("9876543210987");

    let (procedure, skipped) = parse_row_full(&row, &by_ssn, &by_name, &without_ssn);

    assert_eq!(skipped, vec![]);
    let procedure = procedure.expect("parsed");
    assert_eq!(procedure.patient_temp_id, "p-2");
}

#[test]
fn exi_032_a_row_ssn_no_patient_holds_never_goes_to_one_of_the_same_name_with_another_ssn() {
    // Marie Dupont holds 1234567890123; the row names her with another SSN.
    let mut row = monthly_row("Marie Dupont", "50", "15/01/2026", "");
    row[0] = s("9 87 65 43 210 987");

    let (procedure, skipped) = parse_row(&row);

    assert!(procedure.is_none());
    assert_eq!(
        skipped[0].reason,
        SkipReason::PatientNotFound {
            name: "Marie Dupont".to_string()
        }
    );
}

#[test]
fn test_621_exi_020_a_row_too_short_for_its_date_is_reported() {
    let (procedure, skipped) = parse_row(&[s("1234567890123"), s("Marie Dupont")]);

    assert!(procedure.is_none());
    assert_eq!(
        skipped[0].reason,
        SkipReason::InsufficientColumns { needed: 7 }
    );
}

#[test]
fn test_621_exi_020_each_parse_time_cause_is_reported() {
    let cases = [
        (
            monthly_row("", "50", "15/01/2026", ""),
            SkipReason::MissingPatientName,
        ),
        (
            monthly_row("Paul Inconnu", "50", "15/01/2026", ""),
            SkipReason::PatientNotFound {
                name: "Paul Inconnu".to_string(),
            },
        ),
        (
            monthly_row("Marie Dupont", "abc", "15/01/2026", ""),
            SkipReason::InvalidAmount {
                value: "abc".to_string(),
            },
        ),
    ];
    for (row, reason) in cases {
        // An unknown SSN, so the name decides.
        let mut row = row;
        row[0] = s("");
        let (procedure, skipped) = parse_row(&row);
        assert!(procedure.is_none(), "{reason:?}");
        assert_eq!(skipped[0].reason, reason);
    }

    let mut with_fund = monthly_row("Marie Dupont", "50", "15/01/2026", "");
    with_fund[3] = s("99");
    let (_, skipped) = parse_row(&with_fund);
    assert_eq!(
        skipped[0].reason,
        SkipReason::FundNotFound {
            identifier: "99".to_string()
        }
    );
}

#[test]
fn exi_020_an_amount_that_is_no_positive_number_is_reported() {
    for value in ["inf", "-inf", "infinity", "NaN", "1e300", "0", "-50"] {
        let (procedure, skipped) = parse_row(&monthly_row("Marie Dupont", value, "15/01/2026", ""));

        assert!(procedure.is_none(), "{value}");
        assert_eq!(
            reasons(&skipped),
            [SkipReason::InvalidAmount {
                value: value.to_string()
            }]
        );
    }
}

/// `Versé` and `En attente` follow the ten columns of `monthly_row`: fund + 7 and + 8.
fn row_paid_and_awaited(paid: &str, awaited: &str) -> Vec<calamine::Data> {
    let mut row = monthly_row("Marie Dupont", "50", "15/01/2026", "");
    row.extend([s(paid), s(awaited)]);
    row
}

#[test]
fn exi_020_an_amount_paid_that_is_no_number_is_reported() {
    for value in ["inf", "NaN", "1e300", "45,50", "#N/A", "oui"] {
        let (procedure, skipped) = parse_row(&row_paid_and_awaited(value, ""));

        assert!(procedure.is_none(), "{value}");
        assert_eq!(
            reasons(&skipped),
            [SkipReason::InvalidPaidAmount {
                value: value.to_string()
            }]
        );
    }
}

#[test]
fn exi_020a_the_billed_amount_is_reported_before_the_amount_paid() {
    let mut row = row_paid_and_awaited("oui", "");
    row[5] = s("abc");

    let (_, skipped) = parse_row(&row);

    assert_eq!(
        reasons(&skipped),
        [SkipReason::InvalidAmount {
            value: "abc".to_string()
        }]
    );
}

#[test]
fn test_1098_an_awaited_amount_that_is_no_number_is_not_read() {
    let paid_and_awaited = |paid: &str, awaited: &str| {
        let (procedure, _) = parse_row(&row_paid_and_awaited(paid, awaited));
        let procedure = procedure.expect("the row is read");
        assert_eq!(procedure.amount, 50_000);
        (procedure.paid_amount, procedure.awaited_amount)
    };

    assert_eq!(paid_and_awaited("20.5", "NaN"), (Some(20_500), None));
    assert_eq!(
        paid_and_awaited("20.5", "29.5"),
        (Some(20_500), Some(29_500))
    );
}

#[test]
fn test_621_exi_220_a_short_n_a_row_is_not_reported() {
    let (procedure, skipped) = parse_row(&[s("1234567890123"), s("#N/A")]);

    assert!(procedure.is_none());
    assert!(skipped.is_empty());
}

#[test]
fn test_621_exi_220_an_empty_row_and_an_n_a_row_are_not_reported() {
    let (empty, empty_skips) = parse_row(&monthly_row("", "", "", ""));
    let (n_a, n_a_skips) = parse_row(&monthly_row("#N/A", "50", "not-a-date", ""));

    assert!(empty.is_none() && n_a.is_none());
    assert!(empty_skips.is_empty() && n_a_skips.is_empty());
}

/// A cell Excel holds as a date, or as an elapsed time.
fn dated(serial: f64, kind: calamine::ExcelDateTimeType) -> calamine::Data {
    calamine::Data::DateTime(calamine::ExcelDateTime::new(serial, kind, false))
}

#[test]
fn exi_022_a_cell_held_as_a_date_is_read_whatever_its_year() {
    use calamine::ExcelDateTimeType::DateTime;
    let cells = [
        (dated(46034.0, DateTime), "2026-01-12"),
        (dated(46034.75, DateTime), "2026-01-12"),
        (dated(240226.0, DateTime), "2557-09-17"),
        (
            calamine::Data::DateTimeIso("2026-01-12T00:00:00".to_string()),
            "2026-01-12",
        ),
        // The same day in a workbook that counts from 1904.
        (
            calamine::Data::DateTime(calamine::ExcelDateTime::new(44572.0, DateTime, true)),
            "2026-01-12",
        ),
    ];
    for (cell, expected) in cells {
        let mut row = monthly_row("Marie Dupont", "50", "", "");
        row[6] = cell.clone();
        row[9] = cell;

        let (procedure, skipped) = parse_row(&row);

        assert_eq!(skipped, vec![]);
        let procedure = procedure.expect("parsed");
        assert_eq!(procedure.procedure_date, expected);
        assert_eq!(procedure.confirmed_payment_date.as_deref(), Some(expected));
    }
}

#[test]
fn exi_022_a_cell_of_digits_alone_or_of_a_time_is_not_a_date() {
    use calamine::ExcelDateTimeType::{DateTime, TimeDelta};
    let cells = [
        (s("240226"), "240226"),
        (s(" 46034 "), "46034"),
        (calamine::Data::Int(46034), "46034"),
        (calamine::Data::Float(46034.0), "46034"),
        (calamine::Data::Float(46034.5), "46034.5"),
        (dated(46034.0, TimeDelta), "46034"),
        (dated(0.5, DateTime), "0.5"),
    ];
    for (cell, value) in cells {
        let mut row = monthly_row("Marie Dupont", "50", "", "");
        row[6] = cell.clone();
        let (procedure, skipped) = parse_row(&row);
        assert!(procedure.is_none(), "{value}");
        let value = value.to_string();
        assert_eq!(
            skipped[0].reason,
            SkipReason::UnrecognizedDateFormat {
                value: value.clone()
            }
        );

        // The payment date reaches the import as typed, which refuses it (EXI-280).
        let mut row = monthly_row("Marie Dupont", "50", "15/01/2026", "");
        row[9] = cell;
        let (procedure, _) = parse_row(&row);
        let procedure = procedure.expect("parsed");
        assert_eq!(procedure.confirmed_payment_date, Some(value));
    }
}

#[test]
fn test_621_exi_280_a_malformed_rembse_reaches_the_import_verbatim() {
    let (procedure, skipped) = parse_row(&monthly_row(
        "Marie Dupont",
        "50",
        "15/01/2026",
        "31/02/2026",
    ));

    assert!(skipped.is_empty());
    assert_eq!(
        procedure
            .expect("the row parses")
            .confirmed_payment_date
            .as_deref(),
        Some("31/02/2026")
    );
}

#[test]
fn col_idx_parses_explicit_column_positions() {
    // All optional columns present; positions must be read from header, not defaulted
    let header = vec![
        s("CODE"),       // 0
        s("NOM"),        // 1 — patient always = 1
        s("NOM SECU"),   // 2
        s("CAISSE"),     // 3 → fund
        s("ADRESSE"),    // 4
        s("TARIF"),      // 5 → amount
        s("DATE"),       // 6 → date
        s("ENVOI"),      // 7
        s("T"),          // 8 → payment_method
        s("REMBSE"),     // 9 → confirmed_payment_date
        s("Versé"),      // 10 → paid_amount
        s("En attente"), // 11 → awaited_amount
    ];
    let col = ColIdx::from_header_row(&header).expect("valid header should parse");
    assert_eq!(col.fund, 3);
    assert_eq!(col.amount, 5);
    assert_eq!(col.date, 6);
    assert_eq!(col.payment_method, Some(8));
    assert_eq!(col.confirmed_payment_date, Some(9));
    assert_eq!(col.paid_amount, Some(10));
    assert_eq!(col.awaited_amount, 11);
    assert_eq!(col.patient, 1);
}

#[test]
fn col_idx_applies_fund_relative_offsets_when_optional_columns_absent() {
    // Only the three required columns; optional columns should default to fund + fixed offset
    let header = vec![
        calamine::Data::Empty, // 0
        calamine::Data::Empty, // 1
        calamine::Data::Empty, // 2
        s("CAISSE"),           // 3 → fund
        calamine::Data::Empty, // 4
        s("TARIF"),            // 5 → amount
        s("DATE"),             // 6 → date
    ];
    let col = ColIdx::from_header_row(&header).expect("valid header should parse");
    // Defaults: T = fund+5, REMBSE = fund+6, Versé = fund+7, En attente = fund+8
    assert_eq!(col.payment_method, Some(8)); // 3+5
    assert_eq!(col.confirmed_payment_date, Some(9)); // 3+6
    assert_eq!(col.paid_amount, Some(10)); // 3+7
    assert_eq!(col.awaited_amount, 11); // 3+8
}

#[test]
fn col_idx_returns_none_when_required_column_missing() {
    // TARIF missing — amount cannot be located
    let header = vec![s("CAISSE"), s("DATE")];
    assert!(ColIdx::from_header_row(&header).is_none());
}

#[test]
fn col_idx_returns_none_for_empty_header() {
    assert!(ColIdx::from_header_row(&[]).is_none());
}

#[test]
fn col_idx_column_matching_is_case_insensitive_for_required_columns() {
    let header = vec![s("caisse"), s("tarif"), s("date")];
    assert!(ColIdx::from_header_row(&header).is_some());
}

// --- is_excel_error ---

#[test]
fn is_excel_error_detects_div_zero() {
    assert!(is_excel_error("#DIV/0!"));
}

#[test]
fn is_excel_error_detects_n_a() {
    assert!(is_excel_error("#N/A"));
}

#[test]
fn is_excel_error_detects_ref_error() {
    assert!(is_excel_error("#REF!"));
}

#[test]
fn is_excel_error_rejects_normal_cell_value() {
    assert!(!is_excel_error("CPAM"));
}

#[test]
fn is_excel_error_rejects_hash_without_bang_and_not_na() {
    // Starts with # but neither ends with ! nor equals "#N/A"
    assert!(!is_excel_error("#UNKNOWN"));
}

#[test]
fn is_excel_error_trims_surrounding_whitespace() {
    assert!(is_excel_error("  #DIV/0!  "));
}

// --- A row's patient name (#789: EXI-020A, EXI-031, EXI-080) ---

fn reasons(skipped: &[SkippedRow]) -> Vec<SkipReason> {
    skipped.iter().map(|r| r.reason.clone()).collect()
}

#[test]
fn exi_031_a_name_with_spaces_at_its_ends_finds_its_patient_with_no_code() {
    let mut row = monthly_row("  Marie Dupont ", "50", "15/01/2026", "");
    row[0] = s("");

    let (procedure, skipped) = parse_row(&row);

    assert_eq!(skipped, vec![]);
    let procedure = procedure.expect("parsed");
    assert_eq!(procedure.patient_temp_id, "p-1");
}

#[test]
fn exi_031_a_spaced_name_with_an_excel_error_code_finds_its_patient() {
    let mut row = monthly_row("Marie Dupont  ", "50", "15/01/2026", "");
    row[0] = s("#REF!");

    let (procedure, skipped) = parse_row(&row);

    assert_eq!(skipped, vec![]);
    let procedure = procedure.expect("parsed");
    assert_eq!(procedure.patient_temp_id, "p-1");
}

#[test]
fn exi_031_a_spaced_name_with_an_invalid_code_finds_the_code_suffixed_patient() {
    let by_name = HashMap::from([("marie dupont (code: 12ab)".to_string(), "p-3".to_string())]);
    let mut row = monthly_row(" Marie Dupont ", "50", "15/01/2026", "");
    row[0] = s("12AB");

    let (procedure, skipped) = parse_row_full(&row, &HashMap::new(), &by_name, &HashMap::new());

    assert_eq!(skipped, vec![]);
    let procedure = procedure.expect("parsed");
    assert_eq!(procedure.patient_temp_id, "p-3");
}

#[test]
fn exi_020a_an_excel_error_name_other_than_n_a_is_reported_as_a_missing_name() {
    for name in ["#REF!", " #DIV/0! "] {
        let row = monthly_row(name, "50", "15/01/2026", "");

        let (procedure, skipped) = parse_row(&row);

        assert!(procedure.is_none(), "{name}");
        assert_eq!(
            reasons(&skipped),
            vec![SkipReason::MissingPatientName],
            "{name}"
        );
    }
}

#[test]
fn exi_020a_a_whitespace_only_name_is_reported_as_a_missing_name() {
    let row = monthly_row("   ", "50", "15/01/2026", "");

    let (procedure, skipped) = parse_row(&row);

    assert!(procedure.is_none());
    assert_eq!(reasons(&skipped), vec![SkipReason::MissingPatientName]);
}

#[test]
fn exi_020a_an_excel_error_name_with_a_bad_date_is_reported_under_the_date() {
    let row = monthly_row("#REF!", "50", "not a date", "");

    let (procedure, skipped) = parse_row(&row);

    assert!(procedure.is_none());
    assert_eq!(
        reasons(&skipped),
        vec![SkipReason::UnrecognizedDateFormat {
            value: "not a date".to_string()
        }]
    );
}

#[test]
fn exi_020a_a_short_row_with_an_excel_error_name_is_reported_as_short() {
    let row = vec![s("1234567890123"), s("#REF!"), s(""), s("")];

    let (procedure, skipped) = parse_row(&row);

    assert!(procedure.is_none());
    assert_eq!(
        reasons(&skipped),
        vec![SkipReason::InsufficientColumns { needed: 7 }]
    );
}

#[test]
fn exi_020a_the_patient_is_reported_before_the_fund() {
    let mut row = monthly_row("Paul Inconnu", "50", "15/01/2026", "");
    row[0] = s("");
    row[3] = s("999");

    let (_, skipped) = parse_row(&row);

    assert_eq!(
        reasons(&skipped),
        vec![SkipReason::PatientNotFound {
            name: "Paul Inconnu".to_string()
        }]
    );
}

#[test]
fn exi_020a_the_fund_is_reported_before_the_amount() {
    let mut row = monthly_row("Marie Dupont", "abc", "15/01/2026", "");
    row[3] = s("999");

    let (_, skipped) = parse_row(&row);

    assert_eq!(
        reasons(&skipped),
        vec![SkipReason::FundNotFound {
            identifier: "999".to_string()
        }]
    );
}

#[test]
fn exi_030b_a_whitespace_only_code_finds_the_patient_by_name() {
    let mut row = monthly_row("Marie Dupont", "50", "15/01/2026", "");
    row[0] = s("   ");

    let (procedure, skipped) = parse_row(&row);

    assert_eq!(skipped, vec![]);
    let procedure = procedure.expect("parsed");
    assert_eq!(procedure.patient_temp_id, "p-1");
}

#[test]
fn exi_080_patient_not_found_carries_the_trimmed_name() {
    let mut row = monthly_row("  Paul Inconnu ", "50", "15/01/2026", "");
    row[0] = s("");

    let (_, skipped) = parse_row(&row);

    assert_eq!(
        reasons(&skipped),
        vec![SkipReason::PatientNotFound {
            name: "Paul Inconnu".to_string()
        }]
    );
}

#[test]
fn exi_023_a_typed_day_that_does_not_exist_has_a_cause_of_its_own() {
    for value in [
        "31/11/2026",
        "30-02-2026",
        "2026-11-31",
        "1/13/2026",
        "00/11/2026",
    ] {
        let (procedure, skipped) = parse_row(&monthly_row("Marie Dupont", "50", value, ""));

        assert!(procedure.is_none(), "{value}");
        let value = value.to_string();
        assert_eq!(reasons(&skipped), [SkipReason::DayDoesNotExist { value }]);
    }
}

#[test]
fn exi_023_a_text_without_a_date_s_format_is_not_recognised() {
    for value in [
        "31/11/26",
        "2026/11/31",
        "31/11-2026",
        "31 nov 2026",
        "311/1/2026",
    ] {
        let (_, skipped) = parse_row(&monthly_row("Marie Dupont", "50", value, ""));

        let value = value.to_string();
        assert_eq!(
            reasons(&skipped),
            [SkipReason::UnrecognizedDateFormat { value }]
        );
    }
}

#[test]
fn exi_220_a_skipped_row_gives_the_name_typed_on_one_line_and_none_when_missing() {
    let reported = |name: &str| {
        let (_, skipped) = parse_row(&monthly_row(name, "50", "", ""));
        skipped[0].patient_name.clone()
    };

    assert_eq!(
        reported("  Marie\nDupont "),
        Some("Marie Dupont".to_string())
    );
    assert_eq!(reported(""), None);
    assert_eq!(reported("#REF!"), None);

    let short = vec![s(""), s("Marie Dupont"), s("")];
    let (_, skipped) = parse_row(&short);
    assert_eq!(skipped[0].patient_name.as_deref(), Some("Marie Dupont"));
}
