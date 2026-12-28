//! #1270 — a PDF is read in another process of the application: whatever the reading does,
//! the application stays open. Alone in its file: the program that reads is kept once.

use std::path::Path;

use patient_manager_app::shared::pdf_apart::read_with;
use patient_manager_app::shared::pdf_extractor;
use patient_manager_app::use_cases::fund_payment_reconciliation::extract_pdf_text;

async fn read(pdf: &Path) -> Result<String, String> {
    read_with(env!("CARGO_BIN_EXE_patient_manager_app").into());
    (extract_pdf_text(pdf.to_string_lossy().into_owned()).await).map_err(|e| format!("{e:?}"))
}

#[tokio::test]
async fn test_1270_a_statement_is_read_apart_as_it_is_read_here() -> anyhow::Result<()> {
    let statement = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/fund_pdf/happy_path_multi_fund.pdf");

    let apart = read(&statement).await;

    assert_eq!(apart, Ok(pdf_extractor::extract_pdf_text(&statement)?));
    Ok(())
}

#[tokio::test]
async fn test_1270_a_reading_that_ends_its_process_is_an_unreadable_pdf() -> anyhow::Result<()> {
    let objects = [
        "<</Type/Catalog/Pages 2 0 R>>",
        "<</Type/Pages/Kids[3 0 R]/Count 1/MediaBox[0 0 9 9]>>",
        "<</Type/Page/Parent 2 0 R/Contents 4 0 R/Resources<</XObject<</D 4 0 R>>>>>>",
        "<</Length 5>>\nstream\n/D Do\nendstream",
    ];
    let mut pdf = "%PDF-1.4\n".to_string();
    let mut entries = String::new();
    for (number, object) in (1..).zip(objects) {
        entries += &format!("{:010} 00000 n \n", pdf.len());
        pdf += &format!("{number} 0 obj\n{object}\nendobj\n");
    }
    let xref = pdf.len();
    pdf += &format!("xref\n0 5\n0000000000 65535 f \n{entries}trailer<</Size 5/Root 1 0 R>>\n");
    pdf += &format!("startxref\n{xref}\n%%EOF");
    let folder = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR"))?;
    let path = folder.path().join("statement.pdf");
    std::fs::write(&path, pdf)?;

    let apart = read(&path).await;

    let refusal = apart.expect_err("an unreadable PDF");
    assert!(refusal.contains("PdfExtractionFailed"), "{refusal}");
    Ok(())
}
