use super::*;
use crate::use_cases::excel_import::parser::ExcelParserService;
use std::io::Write;
use std::path::PathBuf;
use tempfile::TempDir;
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

/// A workbook of one empty sheet, with `padding` zeros in each of two more entries.
fn workbook(padding: usize) -> (TempDir, PathBuf) {
    build(&[("Jan", "")], padding)
}

/// A workbook of `sheets`, each a name and its rows in XML, and the shared text `0123456789`.
fn build(sheets: &[(&str, &str)], padding: usize) -> (TempDir, PathBuf) {
    const PARTS: [(&str, &str); 3] = [
        (
            "[Content_Types].xml",
            r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"/>"#,
        ),
        (
            "_rels/.rels",
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#,
        ),
        (
            "xl/sharedStrings.xml",
            r#"<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><si><t>0123456789</t></si></sst>"#,
        ),
    ];
    let mut parts: Vec<(String, String)> = PARTS
        .iter()
        .map(|(name, text)| (name.to_string(), text.to_string()))
        .collect();
    let (mut links, mut names) = (String::new(), String::new());
    for (i, (name, rows)) in sheets.iter().enumerate() {
        let id = i + 1;
        links.push_str(&format!(r#"<Relationship Id="rId{id}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet{id}.xml"/>"#));
        names.push_str(&format!(
            r#"<sheet name="{name}" sheetId="{id}" r:id="rId{id}"/>"#
        ));
        parts.push((
            format!("xl/worksheets/sheet{id}.xml"),
            format!(r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>{rows}</sheetData></worksheet>"#),
        ));
    }
    parts.push((
        "xl/_rels/workbook.xml.rels".to_string(),
        format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{links}<Relationship Id="rIdS" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings" Target="sharedStrings.xml"/></Relationships>"#),
    ));
    parts.push((
        "xl/workbook.xml".to_string(),
        format!(r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets>{names}</sheets></workbook>"#),
    ));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workbook.xlsx");
    let mut zip = ZipWriter::new(File::create(&path).unwrap());
    let options = SimpleFileOptions::default();
    for (name, text) in parts {
        zip.start_file(name, options).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    for name in ["xl/media/a.bin", "xl/media/b.bin"] {
        zip.start_file(name, options).unwrap();
        zip.write_all(&vec![0; padding]).unwrap();
    }
    zip.finish().unwrap();
    (dir, path)
}

fn is_refused(result: Result<Xlsx<File>, ExcelImportError>) -> bool {
    matches!(result, Err(ExcelImportError::InvalidFormat))
}

#[test]
fn exi_011_a_workbook_within_both_limits_opens() {
    let (_dir, path) = workbook(10);
    let workbook = open(&path).unwrap();
    assert_eq!(workbook.sheet_names(), ["Jan"]);
}

#[test]
fn exi_011_a_file_above_its_limit_is_refused() {
    let (_dir, path) = workbook(10);
    let size = path.metadata().unwrap().len();
    assert!(open_within(&path, size, MAX_CONTENT_BYTES).is_ok());
    assert!(is_refused(open_within(&path, size - 1, MAX_CONTENT_BYTES)));
}

/// The entries count together: neither reaches the limit alone.
#[test]
fn exi_s7_a_small_file_with_a_huge_content_is_refused() {
    let (_dir, path) = workbook(600_000);
    let size = path.metadata().unwrap().len();
    assert!(size < 10_000);
    assert!(is_refused(open_within(&path, MAX_FILE_BYTES, 1_000_000)));
    assert!(open_within(&path, MAX_FILE_BYTES, 2_000_000).is_ok());
}

/// The refusal of `sheets` under small limits: `cells` a sheet, `text` bytes of text.
fn refusal(sheets: &[(&str, &str)], cells: u64, text: u64) -> Option<ExcelImportError> {
    let (_dir, path) = build(sheets, 0);
    let mut workbook = open_within(&path, MAX_FILE_BYTES, MAX_CONTENT_BYTES).unwrap();
    ensure_sheets_within(&mut workbook, cells, text).err()
}

fn too_large(sheet: &str, last_cell: &str) -> Option<ExcelImportError> {
    Some(ExcelImportError::SheetTooLarge {
        sheet: sheet.to_string(),
        last_cell: last_cell.to_string(),
    })
}

/// Four cells wide and three high, from `B2` to `E4`: twelve cells, the last one not filled.
const TWELVE_CELLS: &str =
    r#"<row r="2"><c r="E2"><v>1</v></c></row><row r="4"><c r="B4"><v>1</v></c></row>"#;

#[test]
fn exi_s8_a_word_in_the_very_last_cell_refuses_the_workbook() {
    let rows = r#"<row r="2"><c r="A2"><v>1</v></c></row><row r="1048576"><c r="XFD1048576" t="s"><v>0</v></c></row>"#;
    let (_dir, path) = build(&[("Janvier", rows)], 0);
    assert_eq!(open(&path).err(), too_large("Janvier", "XFD1048576"));
}

#[test]
fn exi_012_a_sheet_spans_the_rectangle_of_its_filled_cells() {
    assert_eq!(refusal(&[("Jan", TWELVE_CELLS)], 12, 100), None);
    assert_eq!(
        refusal(&[("Jan", TWELVE_CELLS)], 11, 100),
        too_large("Jan", "E4")
    );
}

#[test]
fn exi_012_a_formatted_cell_is_not_filled_and_an_empty_text_is() {
    let formatted = r#"<row r="1"><c r="A1"><v>1</v></c><c r="Z1" s="1"/></row>"#;
    let empty_text =
        r#"<row r="1"><c r="A1"><v>1</v></c><c r="Z1" t="str"><f>""</f><v></v></c></row>"#;
    assert_eq!(refusal(&[("Jan", formatted)], 1, 100), None);
    assert_eq!(
        refusal(&[("Jan", empty_text)], 1, 100),
        too_large("Jan", "Z1")
    );
}

#[test]
fn exi_012_the_first_too_large_sheet_the_import_reads_is_named() {
    let sheets = [
        ("Notes", TWELVE_CELLS),
        ("Secu", ""),
        ("Février", TWELVE_CELLS),
        ("Patiente", TWELVE_CELLS),
    ];
    assert_eq!(refusal(&sheets, 11, 100), too_large("Février", "E4"));
    assert_eq!(refusal(&sheets[..2], 11, 100), None);
}

/// Three cells show the same ten-byte text: two in a sheet, one in another.
#[test]
fn exi_013_a_text_counts_once_for_each_cell_that_shows_it() {
    let two = r#"<row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>0</v></c></row>"#;
    let one = r#"<row r="1"><c r="A1" t="inlineStr"><is><t>0123456789</t></is></c></row>"#;
    let sheets = [("Jan", two), ("Secu", one), ("Notes", two)];
    assert_eq!(refusal(&sheets, 100, 30), None);
    assert_eq!(
        refusal(&sheets, 100, 29),
        Some(ExcelImportError::InvalidFormat)
    );
}

#[test]
fn exi_013_a_sheet_too_large_is_said_before_too_much_text() {
    let text = r#"<row r="1"><c r="A1" t="s"><v>0</v></c></row>"#;
    let sheets = [("Jan", text), ("Mars", TWELVE_CELLS)];
    assert_eq!(refusal(&sheets, 11, 5), too_large("Mars", "E4"));
}

fn unreadable_sheet(sheet: &str) -> Option<ExcelImportError> {
    Some(ExcelImportError::SheetUnreadable {
        sheet: sheet.to_string(),
    })
}

/// A first row read in full, then a cell cut short: the sheet is damaged at its end.
const DAMAGED: &str =
    r#"<row r="1"><c r="A1"><v>1</v></c></row><row r="2"><c r="E4"><v>1</v></c><c r="A2"><v>1"#;

#[test]
fn exi_014_an_unreadable_sheet_the_import_reads_refuses_the_workbook() {
    for sheet in ["Patiente", "Secu", "Janvier"] {
        let sheets = [("Notes", DAMAGED), (sheet, DAMAGED)];
        assert_eq!(refusal(&sheets, 100, 100), unreadable_sheet(sheet));
    }
}

#[test]
fn exi_014_an_absent_sheet_or_an_unreadable_one_the_import_ignores_is_allowed() {
    assert_eq!(refusal(&[("Jan", "")], 100, 100), None);
    assert_eq!(refusal(&[("Jan", ""), ("Notes", DAMAGED)], 100, 100), None);
}

#[test]
fn exi_014a_the_first_unreadable_or_too_large_sheet_is_named() {
    let sheets = [("Mars", TWELVE_CELLS), ("Secu", DAMAGED)];
    assert_eq!(refusal(&sheets, 11, 100), too_large("Mars", "E4"));
    let sheets = [("Secu", DAMAGED), ("Mars", TWELVE_CELLS)];
    assert_eq!(refusal(&sheets, 11, 100), unreadable_sheet("Secu"));
}

#[test]
fn exi_014a_a_sheet_both_too_large_and_unreadable_is_unreadable() {
    assert_eq!(
        refusal(&[("Jan", DAMAGED)], 3, 100),
        unreadable_sheet("Jan")
    );
}

#[test]
fn exi_014a_an_unreadable_sheet_is_said_before_too_much_text() {
    let text = r#"<row r="1"><c r="A1" t="s"><v>0</v></c></row>"#;
    let sheets = [("Jan", text), ("Secu", DAMAGED)];
    assert_eq!(refusal(&sheets, 100, 5), unreadable_sheet("Secu"));
}

#[test]
fn b44_the_log_of_an_unreadable_sheet_says_nothing_of_its_cells() {
    let rows = r#"<row r="1"><c r="A1" t="b"><v>Claire</v></c></row>"#;
    let (_dir, path) = build(&[("Patiente", rows)], 0);
    let mut workbook = open_within(&path, MAX_FILE_BYTES, MAX_CONTENT_BYTES).unwrap();
    let mut cells = workbook.worksheet_cells_reader("Patiente").unwrap();
    let cause = cells.next_cell().unwrap_err();
    assert!(cause.to_string().contains("Claire"));
    assert_eq!(kind(&cause), "Unrecognized");
}

/// The sheet's first row comes before the damage, and the month is intact: neither is kept.
#[tokio::test]
async fn exi_s9_a_damaged_patients_sheet_refuses_the_whole_workbook() {
    let january = r#"<row r="1"><c r="A1"><v>1</v></c></row>"#;
    let (_dir, path) = build(&[("Patiente", DAMAGED), ("Janvier", january)], 0);
    let read = ExcelParserService::parse_excel(&path).await;
    assert_eq!(read.err(), unreadable_sheet("Patiente"));
}
