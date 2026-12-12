use super::*;

fn s(v: &str) -> calamine::Data {
    calamine::Data::String(v.to_string())
}

// --- Patiente and Secu sheets (EXI-030, EXI-080, EXI-090; DEBT-035, DEBT-046) ---

fn issues() -> ParsingIssues {
    ParsingIssues {
        skipped_rows: Vec::new(),
        missing_sheets: Vec::new(),
    }
}

fn patient_row(name: &str, ssn: &str) -> Vec<calamine::Data> {
    vec![s(name), s(""), s(ssn), s("")]
}

#[test]
fn exi_030_a_patient_sheet_ssn_that_is_not_13_digits_goes_into_the_name() {
    let rows = [patient_row("Patient A", "12345")];

    let patients =
        ExcelParserService::patients_from_rows(rows.iter().map(Vec::as_slice), &mut issues());

    assert_eq!(patients.len(), 1);
    assert_eq!(patients[0].ssn, "");
    assert_eq!(patients[0].name, "Patient A (code: 12345)");
}

#[test]
fn exi_030_a_valid_patient_sheet_ssn_is_kept() {
    let rows = [patient_row("Patient A", "1234567890123")];

    let patients =
        ExcelParserService::patients_from_rows(rows.iter().map(Vec::as_slice), &mut issues());

    assert_eq!(patients[0].ssn, "1234567890123");
    assert_eq!(patients[0].name, "Patient A");
}

#[test]
fn exi_030_a_patient_sheet_ssn_typed_with_spaces_is_valid() {
    let rows = [
        patient_row("Patient A", "1 23 45 67 890 123"),
        patient_row("Patient B", "2\u{a0}23\u{202f}45 67\t890 123"),
    ];

    let patients =
        ExcelParserService::patients_from_rows(rows.iter().map(Vec::as_slice), &mut issues());

    let kept: Vec<(&str, &str)> = patients
        .iter()
        .map(|p| (p.name.as_str(), p.ssn.as_str()))
        .collect();
    assert_eq!(
        kept,
        vec![
            ("Patient A", "1234567890123"),
            ("Patient B", "2234567890123")
        ]
    );
}

#[test]
fn exi_030_a_code_not_13_digits_once_its_spaces_removed_stays_a_code() {
    let rows = [patient_row("Patient A", "12 345")];

    let patients =
        ExcelParserService::patients_from_rows(rows.iter().map(Vec::as_slice), &mut issues());

    assert_eq!(
        (patients[0].name.as_str(), patients[0].ssn.as_str()),
        ("Patient A (code: 12 345)", "")
    );
}

#[test]
fn exi_080_an_ssn_with_and_without_spaces_is_one_patient() {
    let rows = [
        patient_row("Patient A", "1 23 45 67 890 123"),
        patient_row("Patient A bis", "1234567890123"),
    ];

    let patients =
        ExcelParserService::patients_from_rows(rows.iter().map(Vec::as_slice), &mut issues());

    let names: Vec<&str> = patients.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, vec!["Patient A"]);
}

#[test]
fn exi_080_two_patient_sheet_rows_with_the_same_key_are_one_patient() {
    let rows = [
        patient_row("Patient A", "1234567890123"),
        patient_row("Patient A bis", "1234567890123"),
        patient_row("Patient B", ""),
        patient_row("patient b", ""),
    ];

    let patients =
        ExcelParserService::patients_from_rows(rows.iter().map(Vec::as_slice), &mut issues());

    let names: Vec<&str> = patients.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, vec!["Patient A", "Patient B"]);
}

#[test]
fn exi_030_a_patient_sheet_ssn_that_is_an_excel_error_reads_as_missing() {
    let rows = [patient_row("Patient A", "#N/A")];

    let patients =
        ExcelParserService::patients_from_rows(rows.iter().map(Vec::as_slice), &mut issues());

    assert_eq!(patients.len(), 1);
    assert_eq!(
        (patients[0].name.as_str(), patients[0].ssn.as_str()),
        ("Patient A", "")
    );
}

#[test]
fn exi_040_a_blank_secu_cell_is_a_reported_skip() {
    let rows = [vec![s("  "), s("Fund 75")], vec![s("93"), s(" ")]];
    let mut issues = issues();

    let funds = ExcelParserService::funds_from_rows(rows.iter().map(Vec::as_slice), &mut issues);

    assert!(funds.is_empty());
    let reasons: Vec<_> = issues
        .skipped_rows
        .iter()
        .map(|r| r.reason.clone())
        .collect();
    assert_eq!(
        reasons,
        vec![
            SkipReason::MissingFundIdentifier,
            SkipReason::MissingFundName
        ]
    );
}

#[test]
fn exi_090_two_secu_rows_with_the_same_identifier_are_one_fund() {
    let rows = [
        vec![s("75"), s("Fund 75")],
        vec![s("75"), s("Fund 75 again")],
        vec![s("93"), s("Fund 93")],
    ];

    let funds = ExcelParserService::funds_from_rows(rows.iter().map(Vec::as_slice), &mut issues());

    let names: Vec<&str> = funds.iter().map(|f| f.fund_name.as_str()).collect();
    assert_eq!(names, vec!["Fund 75", "Fund 93"]);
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
    let funds = HashMap::new();
    let lookups = RowLookups {
        patient_by_ssn: by_ssn,
        patient_by_name: by_name,
        patient_without_ssn_by_name: without_ssn,
        fund_by_identifier: &funds,
    };
    let mut issues = ParsingIssues {
        skipped_rows: vec![],
        missing_sheets: vec![],
    };
    let procedure =
        ExcelParserService::procedure_from_row(row, &idx, "Jan", 4, &lookups, &mut issues);
    (procedure, issues.skipped_rows)
}

/// EXI-220 (#621): "missing sheets" names the monthly sheets only, never the
/// patient or fund sheet.
#[cfg(feature = "dev-fixtures")]
#[tokio::test]
async fn test_621_exi_220_missing_sheets_name_monthly_sheets_only() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("only_january.xlsx");
    let mut workbook = rust_xlsxwriter::Workbook::new();
    let sheet = workbook.add_worksheet();
    sheet.set_name("Jan").expect("name");
    for (col, label) in [
        "CODE", "NOM", "NOM SECU", "CAISSE", "ADRESSE", "TARIF", "DATE",
    ]
    .iter()
    .enumerate()
    {
        sheet.write_string(0, col as u16, *label).expect("header");
    }
    workbook.save(&path).expect("save");

    let parsed = ExcelParserService::parse_excel(&path)
        .await
        .expect("parses");

    let missing = parsed.parsing_issues.missing_sheets;
    assert!(!missing.contains(&codec::PATIENTE_SHEET.to_string()));
    assert!(!missing.contains(&codec::SECU_SHEET.to_string()));
    assert!(!missing.contains(&"Jan".to_string()));
    assert!(missing.contains(&"Fév".to_string()));
}

/// EXI-030, EXI-080 (#751): with no `Patiente` sheet, the monthly rows'
/// patients are read with their SSN's spaces removed, one patient per SSN.
#[cfg(feature = "dev-fixtures")]
#[tokio::test]
async fn exi_030_monthly_sheet_patients_read_an_ssn_typed_with_spaces() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("no_patient_sheet.xlsx");
    let mut workbook = rust_xlsxwriter::Workbook::new();
    let sheet = workbook.add_worksheet();
    sheet.set_name("Jan").expect("name");
    let rows = [
        [
            "CODE", "NOM", "NOM SECU", "CAISSE", "ADRESSE", "TARIF", "DATE",
        ],
        [
            "1 23 45 67 890 123",
            "Patient A",
            "",
            "",
            "",
            "50",
            "15/01/2026",
        ],
        ["1234567890123", "Patient A", "", "", "", "50", "16/01/2026"],
    ];
    for (r, row) in rows.iter().enumerate() {
        for (c, value) in row.iter().enumerate() {
            sheet
                .write_string(r as u32, c as u16, *value)
                .expect("cell");
        }
    }
    workbook.save(&path).expect("save");

    let parsed = ExcelParserService::parse_excel(&path)
        .await
        .expect("parses");

    let patients: Vec<(&str, &str)> = parsed
        .patients
        .iter()
        .map(|p| (p.name.as_str(), p.ssn.as_str()))
        .collect();
    assert_eq!(patients, vec![("Patient A", "1234567890123")]);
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
    assert_eq!(col.payment_method, 8);
    assert_eq!(col.confirmed_payment_date, 9);
    assert_eq!(col.paid_amount, 10);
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
    assert_eq!(col.payment_method, 8); // 3+5
    assert_eq!(col.confirmed_payment_date, 9); // 3+6
    assert_eq!(col.paid_amount, 10); // 3+7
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

// --- ExcelParserService::is_excel_error ---

#[test]
fn is_excel_error_detects_div_zero() {
    assert!(ExcelParserService::is_excel_error("#DIV/0!"));
}

#[test]
fn is_excel_error_detects_n_a() {
    assert!(ExcelParserService::is_excel_error("#N/A"));
}

#[test]
fn is_excel_error_detects_ref_error() {
    assert!(ExcelParserService::is_excel_error("#REF!"));
}

#[test]
fn is_excel_error_rejects_normal_cell_value() {
    assert!(!ExcelParserService::is_excel_error("CPAM"));
}

#[test]
fn is_excel_error_rejects_hash_without_bang_and_not_na() {
    // Starts with # but neither ends with ! nor equals "#N/A"
    assert!(!ExcelParserService::is_excel_error("#UNKNOWN"));
}

#[test]
fn is_excel_error_trims_surrounding_whitespace() {
    assert!(ExcelParserService::is_excel_error("  #DIV/0!  "));
}

// --- ExcelParserService::parse_excel (integration: file system) ---

#[tokio::test]
async fn parse_excel_returns_invalid_format_for_nonexistent_file() {
    let result = ExcelParserService::parse_excel(Path::new("/path/to/nonexistent/file.xlsx")).await;
    assert!(matches!(
        result.unwrap_err(),
        ExcelImportError::InvalidFormat
    ));
}

#[test]
fn test_ensure_under_cap_refuses_a_file_above_the_cap_only() {
    let mut file = tempfile::tempfile().unwrap();
    std::io::Write::write_all(&mut file, b"12345").unwrap();

    assert!(ExcelParserService::ensure_under_cap(&file, 5).is_ok());
    assert!(matches!(
        ExcelParserService::ensure_under_cap(&file, 4),
        Err(ExcelImportError::InvalidFormat)
    ));
}

#[tokio::test]
async fn parse_excel_returns_invalid_format_for_non_xlsx_file() {
    // Cargo.toml exists but is not an xlsx workbook: File::open succeeds,
    // Xlsx::new fails → InvalidFormat.
    let result = ExcelParserService::parse_excel(Path::new("Cargo.toml")).await;
    assert!(matches!(
        result.unwrap_err(),
        ExcelImportError::InvalidFormat
    ));
}

// --- A row's patient name (#789: EXI-020A, EXI-020B, EXI-031, EXI-080) ---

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
fn exi_020b_a_patiente_row_with_an_excel_error_name_is_reported_n_a_is_not() {
    let rows = [
        patient_row("#REF!", "1234567890123"),
        patient_row("#N/A", "2234567890123"),
    ];
    let mut report = issues();

    let patients =
        ExcelParserService::patients_from_rows(rows.iter().map(Vec::as_slice), &mut report);

    assert!(patients.is_empty());
    assert_eq!(
        reasons(&report.skipped_rows),
        vec![SkipReason::MissingPatientName]
    );
    assert_eq!(report.skipped_rows[0].row_number, 1);
}

#[test]
fn exi_020b_a_short_patiente_row_is_reported_for_its_column_count() {
    let rows = [vec![s("Patient A"), s(""), s("1234567890123")]];
    let mut report = issues();

    let patients =
        ExcelParserService::patients_from_rows(rows.iter().map(Vec::as_slice), &mut report);

    assert!(patients.is_empty());
    assert_eq!(
        reasons(&report.skipped_rows),
        vec![SkipReason::InsufficientColumns { needed: 4 }]
    );
}

#[test]
fn exi_020b_an_empty_or_whitespace_only_patiente_name_is_reported_as_missing() {
    let rows = [
        patient_row("", "1234567890123"),
        patient_row("   ", "2234567890123"),
    ];
    let mut report = issues();

    let patients =
        ExcelParserService::patients_from_rows(rows.iter().map(Vec::as_slice), &mut report);

    assert!(patients.is_empty());
    assert_eq!(
        reasons(&report.skipped_rows),
        vec![
            SkipReason::MissingPatientName,
            SkipReason::MissingPatientName
        ]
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
