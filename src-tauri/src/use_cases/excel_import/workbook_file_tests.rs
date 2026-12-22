use super::*;
use std::io::Write;
use std::path::PathBuf;
use tempfile::TempDir;
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

/// A workbook of one empty sheet, with `padding` zeros in each of two more entries.
fn workbook(padding: usize) -> (TempDir, PathBuf) {
    const PARTS: [(&str, &str); 5] = [
        (
            "[Content_Types].xml",
            r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"/>"#,
        ),
        (
            "_rels/.rels",
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#,
        ),
        (
            "xl/_rels/workbook.xml.rels",
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#,
        ),
        (
            "xl/workbook.xml",
            r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Jan" sheetId="1" r:id="rId1"/></sheets></workbook>"#,
        ),
        (
            "xl/worksheets/sheet1.xml",
            r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData/></worksheet>"#,
        ),
    ];
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workbook.xlsx");
    let mut zip = ZipWriter::new(File::create(&path).unwrap());
    let options = SimpleFileOptions::default();
    for (name, text) in PARTS {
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
