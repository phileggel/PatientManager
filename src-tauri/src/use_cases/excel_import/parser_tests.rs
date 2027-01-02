use super::*;

fn s(v: &str) -> calamine::Data {
    calamine::Data::String(v.to_string())
}

// --- Patiente and Secu sheets (EXI-030, EXI-080, EXI-090; DEBT-035, DEBT-046) ---

fn issues() -> ParsingIssues {
    ParsingIssues {
        skipped_rows: Vec::new(),
        missing_sheets: Vec::new(),
        unread_sheets: Vec::new(),
    }
}

/// The rows of a sheet that starts at A1.
fn numbered(
    rows: &[Vec<calamine::Data>],
) -> impl Iterator<Item = (u32, Cow<'_, [calamine::Data]>)> {
    (1..).zip(rows.iter().map(|row| Cow::Borrowed(row.as_slice())))
}

fn patient_row(name: &str, ssn: &str) -> Vec<calamine::Data> {
    vec![s(name), s(""), s(ssn), s("")]
}

#[test]
fn exi_030_a_patient_sheet_ssn_that_is_not_13_digits_goes_into_the_name() {
    let rows = [patient_row("Patient A", "12345")];

    let patients = ExcelParserService::patients_from_rows(numbered(&rows), &mut issues());

    assert_eq!(patients.len(), 1);
    assert_eq!(patients[0].ssn, "");
    assert_eq!(patients[0].name, "Patient A (code: 12345)");
}

#[test]
fn exi_030_a_valid_patient_sheet_ssn_is_kept() {
    let rows = [patient_row("Patient A", "1234567890123")];

    let patients = ExcelParserService::patients_from_rows(numbered(&rows), &mut issues());

    assert_eq!(patients[0].ssn, "1234567890123");
    assert_eq!(patients[0].name, "Patient A");
}

#[test]
fn exi_030_a_patient_sheet_ssn_typed_with_spaces_is_valid() {
    let rows = [
        patient_row("Patient A", "1 23 45 67 890 123"),
        patient_row("Patient B", "2\u{a0}23\u{202f}45 67\t890 123"),
    ];

    let patients = ExcelParserService::patients_from_rows(numbered(&rows), &mut issues());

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

    let patients = ExcelParserService::patients_from_rows(numbered(&rows), &mut issues());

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

    let patients = ExcelParserService::patients_from_rows(numbered(&rows), &mut issues());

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

    let patients = ExcelParserService::patients_from_rows(numbered(&rows), &mut issues());

    let names: Vec<&str> = patients.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, vec!["Patient A", "Patient B"]);
}

#[test]
fn exi_030_a_patient_sheet_ssn_that_is_an_excel_error_reads_as_missing() {
    let rows = [patient_row("Patient A", "#N/A")];

    let patients = ExcelParserService::patients_from_rows(numbered(&rows), &mut issues());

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

    let funds = ExcelParserService::funds_from_rows(numbered(&rows), &mut issues);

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
fn exi_040_an_excel_error_in_a_secu_cell_is_reported_as_missing_with_its_row() {
    let rows = [
        vec![s("#REF!"), s("Fund 75")],
        vec![s("93"), s(" #DIV/0! ")],
        vec![s("#REF!"), s("#REF!")],
        vec![s("94"), s("Fund 94")],
    ];
    let mut issues = issues();

    let funds = ExcelParserService::funds_from_rows(numbered(&rows), &mut issues);

    let kept: Vec<&str> = funds.iter().map(|f| f.fund_identifier.as_str()).collect();
    assert_eq!(kept, vec!["94"]);
    let reported: Vec<_> = (issues.skipped_rows.iter())
        .map(|r| (r.sheet.as_str(), r.row_number, r.reason.clone()))
        .collect();
    let numbers: Vec<u32> = numbered(&rows).map(|(number, _)| number).collect();
    assert_eq!(
        reported,
        vec![
            ("Secu", numbers[0], SkipReason::MissingFundIdentifier),
            ("Secu", numbers[1], SkipReason::MissingFundName),
            ("Secu", numbers[2], SkipReason::MissingFundIdentifier),
        ]
    );
}

#[test]
fn exi_040_a_secu_row_of_one_column_is_reported_for_it_whatever_it_holds() {
    let rows = [vec![s("93")], vec![s("#REF!")], vec![s("#N/A")]];
    let mut issues = issues();

    let funds = ExcelParserService::funds_from_rows(numbered(&rows), &mut issues);

    assert!(funds.is_empty());
    let reasons: Vec<_> = (issues.skipped_rows.into_iter())
        .map(|r| r.reason)
        .collect();
    assert_eq!(
        reasons,
        vec![SkipReason::InsufficientColumns { needed: 2 }; 3]
    );
}

#[test]
fn exi_040a_an_n_a_secu_cell_is_never_reported_whatever_the_other_holds() {
    let rows = [
        vec![s("#N/A"), s("Fund 75")],
        vec![s("93"), s(" #N/A ")],
        vec![s("#N/A"), s("#REF!")],
        vec![s(""), s("#N/A")],
    ];
    let mut issues = issues();

    let funds = ExcelParserService::funds_from_rows(numbered(&rows), &mut issues);

    assert!(funds.is_empty());
    assert!(issues.skipped_rows.is_empty());
}

#[test]
fn exi_090_two_secu_rows_with_the_same_identifier_are_one_fund() {
    let rows = [
        vec![s("75"), s("Fund 75")],
        vec![s("75"), s("Fund 75 again")],
        vec![s("93"), s("Fund 93")],
    ];

    let funds = ExcelParserService::funds_from_rows(numbered(&rows), &mut issues());

    let names: Vec<&str> = funds.iter().map(|f| f.fund_name.as_str()).collect();
    assert_eq!(names, vec!["Fund 75", "Fund 93"]);
}

/// Saves a workbook of monthly sheets, each with the header row, then its rows.
#[cfg(feature = "dev-fixtures")]
fn save_monthly_sheets(path: &Path, sheets: &[(&str, &[[&str; 7]])]) {
    const HEADER: [&str; 7] = [
        "CODE", "NOM", "NOM SECU", "CAISSE", "ADRESSE", "TARIF", "DATE",
    ];
    let mut workbook = rust_xlsxwriter::Workbook::new();
    for (name, rows) in sheets {
        let sheet = workbook.add_worksheet();
        sheet.set_name(*name).expect("name");
        for (r, row) in std::iter::once(&HEADER).chain(rows.iter()).enumerate() {
            for (c, value) in row.iter().enumerate() {
                sheet
                    .write_string(r as u32, c as u16, *value)
                    .expect("cell");
            }
        }
    }
    workbook.save(path).expect("save");
}

/// EXI-220 (#621): "missing sheets" names the monthly sheets only, never the
/// patient or fund sheet.
#[cfg(feature = "dev-fixtures")]
#[tokio::test]
async fn test_621_exi_220_missing_sheets_name_monthly_sheets_only() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("only_january.xlsx");
    save_monthly_sheets(&path, &[("Jan", &[])]);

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
    save_monthly_sheets(
        &path,
        &[(
            "Jan",
            &[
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
            ],
        )],
    );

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

/// EXI-034 (#1135): a row's SSN is kept with its name when the row itself is skipped.
#[cfg(feature = "dev-fixtures")]
#[tokio::test]
async fn exi_034_a_skipped_rows_ssn_is_kept_with_its_name() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("skipped_row.xlsx");
    let rows = [
        ["1 234567890123", " Patient A ", "", "", "", "50", "no date"],
        ["1234567890123", "#REF!", "", "", "", "50", "16/01/2026"],
        ["12", "Patient A", "", "", "", "50", "17/01/2026"],
    ];
    save_monthly_sheets(&path, &[("Jan", &rows)]);

    let parsed = ExcelParserService::parse_excel(&path)
        .await
        .expect("parses");

    let kept = RowSsn {
        sheet: "Jan".to_string(),
        row_number: 2,
        name: "Patient A".to_string(),
        ssn: "1234567890123".to_string(),
    };
    assert_eq!(parsed.row_ssns, vec![kept]);
    assert!(!parsed.patients_listed);
}

/// EXI-060, EXI-070: the rows of one amount share one temporary type, two amounts never do,
/// and a second parse gives new ones.
#[cfg(feature = "dev-fixtures")]
#[tokio::test]
async fn exi_060_070_one_temporary_type_per_amount_new_at_each_parse() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("repeated_amount.xlsx");
    let row = |amount, date| ["1234567890123", "Patient A", "", "", "", amount, date];
    // The amount of 50 is repeated within a sheet and from one sheet to the other.
    let january = [
        row("50", "15/01/2026"),
        row("60", "16/01/2026"),
        row("50", "17/01/2026"),
    ];
    save_monthly_sheets(
        &path,
        &[("Jan", &january), ("Fév", &[row("50", "16/02/2026")])],
    );

    let mut types_of_50 = Vec::new();
    for _ in 0..2 {
        let parsed = ExcelParserService::parse_excel(&path)
            .await
            .expect("parses");
        let types = |amount: i64| -> Vec<String> {
            parsed
                .procedures
                .iter()
                .filter(|p| p.amount == amount)
                .map(|p| p.procedure_type_tmp_id.clone())
                .collect()
        };
        let (fifty, sixty) = (types(50_000), types(60_000));
        assert_eq!((fifty.len(), sixty.len()), (3, 1));
        assert!(fifty.iter().all(|id| *id == fifty[0]), "one amount, one id");
        assert_ne!(fifty[0], sixty[0], "two amounts, two ids");
        types_of_50.push(fifty[0].clone());
    }
    assert_ne!(types_of_50[0], types_of_50[1], "new ids at each parse");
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

// --- The Patiente sheet's skipped rows (EXI-020B) ---

fn reasons(skipped: &[SkippedRow]) -> Vec<SkipReason> {
    skipped.iter().map(|r| r.reason.clone()).collect()
}

#[test]
fn exi_020b_a_patiente_row_with_an_excel_error_name_is_reported_n_a_is_not() {
    let rows = [
        patient_row("#REF!", "1234567890123"),
        patient_row("#N/A", "2234567890123"),
    ];
    let mut report = issues();

    let patients = ExcelParserService::patients_from_rows(numbered(&rows), &mut report);

    assert!(patients.is_empty());
    assert_eq!(
        reasons(&report.skipped_rows),
        vec![SkipReason::MissingPatientName]
    );
    assert_eq!(report.skipped_rows[0].row_number, 1);
}

#[test]
fn exi_020b_a_short_patiente_row_is_reported_for_its_column_count() {
    let rows = [
        vec![s("Patient A"), s(""), s("1234567890123")],
        vec![s("#REF!"), s(""), s("1234567890123")],
    ];
    let mut report = issues();

    let patients = ExcelParserService::patients_from_rows(numbered(&rows), &mut report);

    assert!(patients.is_empty());
    assert_eq!(
        reasons(&report.skipped_rows),
        vec![SkipReason::InsufficientColumns { needed: 4 }; 2]
    );
    let names = [0, 1].map(|row| report.skipped_rows[row].patient_name.as_deref());
    assert_eq!(names, [Some("Patient A"), None]);
}

#[test]
fn exi_020b_an_empty_or_whitespace_only_patiente_name_is_reported_as_missing() {
    let rows = [
        patient_row("", "1234567890123"),
        patient_row("   ", "2234567890123"),
    ];
    let mut report = issues();

    let patients = ExcelParserService::patients_from_rows(numbered(&rows), &mut report);

    assert!(patients.is_empty());
    assert_eq!(
        reasons(&report.skipped_rows),
        vec![
            SkipReason::MissingPatientName,
            SkipReason::MissingPatientName
        ]
    );
}

/// The one blocking thread is held: a parse that needs it waits, and leaves the runtime free.
#[test]
fn a_workbook_is_read_off_the_runtime_threads() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .max_blocking_threads(1)
        .build()
        .unwrap();
    runtime.block_on(async {
        let (release, held) = std::sync::mpsc::channel::<()>();
        let holder = tokio::task::spawn_blocking(move || held.recv());
        let mut parse = std::pin::pin!(ExcelParserService::parse_excel(Path::new("missing.xlsx")));

        let answered_at_once = tokio::select! {
            biased;
            _ = &mut parse => true,
            () = std::future::ready(()) => false,
        };
        release.send(()).unwrap();
        holder.await.unwrap().unwrap();

        assert!(!answered_at_once, "the parse ran on the runtime's thread");
        assert_eq!(parse.await.err(), Some(ExcelImportError::InvalidFormat));
    });
}

/// A filled cell: its row and its column from 0, its text.
#[cfg(feature = "dev-fixtures")]
type Cell = (u32, u16, &'static str);

/// A workbook of these cells, read back from its file.
#[cfg(feature = "dev-fixtures")]
async fn parsed_cells(sheets: &[(&str, &[Cell])]) -> ParsedExcelData {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("cells.xlsx");
    let mut workbook = rust_xlsxwriter::Workbook::new();
    for (name, cells) in sheets {
        let sheet = workbook.add_worksheet().set_name(*name).expect("name");
        for (row, column, text) in *cells {
            sheet.write_string(*row, *column, *text).expect("cell");
        }
    }
    workbook.save(&path).expect("save");
    ExcelParserService::parse_excel(&path)
        .await
        .expect("parses")
}

/// #1180 — the sheet has no code and no `CODE` title: its first filled column is B.
#[cfg(feature = "dev-fixtures")]
#[tokio::test]
async fn exi_010_a_month_with_an_empty_column_a_gives_its_procedures_to_the_names_of_column_b() {
    let parsed = parsed_cells(&[(
        "Jan",
        &[
            (0, 1, "NOM"),
            (0, 3, "CAISSE"),
            (0, 5, "TARIF"),
            (0, 6, "DATE"),
            (1, 1, "Patient A"),
            (1, 5, "50"),
            (1, 6, "15/01/2026"),
        ],
    )])
    .await;

    assert!(parsed.parsing_issues.skipped_rows.is_empty());
    let patient = &parsed.patients[0];
    assert_eq!(
        (patient.name.as_str(), patient.ssn.as_str()),
        ("Patient A", "")
    );
    assert_eq!(parsed.procedures.len(), 1);
    assert_eq!(parsed.procedures[0].patient_temp_id, patient.temp_id);
    assert_eq!(parsed.procedures[0].amount, 50_000);
}

/// #1180 — two blank lines at the top of each sheet.
#[cfg(feature = "dev-fixtures")]
#[tokio::test]
async fn exi_220_a_skipped_patient_or_fund_line_has_its_number_in_the_workbook() {
    let parsed = parsed_cells(&[
        (
            codec::PATIENTE_SHEET,
            &[(2, 0, "Patient A"), (2, 3, "75"), (3, 0, " "), (3, 3, "75")],
        ),
        (
            codec::SECU_SHEET,
            &[(2, 0, "75"), (2, 1, "Fund 75"), (3, 0, "93")],
        ),
    ])
    .await;

    let skipped: Vec<(&str, u32)> = (parsed.parsing_issues.skipped_rows.iter())
        .map(|row| (row.sheet.as_str(), row.row_number))
        .collect();
    assert_eq!(
        skipped,
        [(codec::PATIENTE_SHEET, 4), (codec::SECU_SHEET, 4)]
    );
}

/// #1180 — a patients sheet filled from column B has no name in column A.
#[cfg(feature = "dev-fixtures")]
#[tokio::test]
async fn exi_010_a_patients_sheet_is_read_from_column_a_though_empty() {
    let parsed =
        parsed_cells(&[(codec::PATIENTE_SHEET, &[(0, 1, "Patient A"), (0, 3, "75")])]).await;

    assert!(parsed.patients.is_empty());
    assert_eq!(
        reasons(&parsed.parsing_issues.skipped_rows),
        [SkipReason::MissingPatientName]
    );
}

/// #1180 — past column D, the titles alone place the columns.
#[cfg(feature = "dev-fixtures")]
#[tokio::test]
async fn exi_010_a_month_that_starts_far_to_the_right_is_still_read_by_its_titles() {
    let parsed = parsed_cells(&[(
        "Jan",
        &[
            (0, 9, "CAISSE"),
            (0, 11, "TARIF"),
            (0, 12, "DATE"),
            (1, 11, "50"),
            (1, 12, "15/01/2026"),
        ],
    )])
    .await;

    assert_eq!(
        reasons(&parsed.parsing_issues.skipped_rows),
        [SkipReason::MissingPatientName]
    );
}

/// EXI-085 — a fund's name typed on two lines.
#[test]
fn exi_085_a_line_break_in_a_fund_name_is_read_as_a_space() {
    let rows = [vec![s("75"), s("Caisse\nde Paris")]];

    let funds = ExcelParserService::funds_from_rows(numbered(&rows), &mut issues());

    assert_eq!(funds[0].fund_name, "Caisse de Paris");
}
