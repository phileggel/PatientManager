use std::cell::RefCell;
use std::fmt;
use std::fs;
use std::io::{self, Read};
use std::path::Path;
use std::rc::Rc;

use anyhow::{anyhow, Context};

/// The largest PDF read: a picked file above it is refused, read no further
/// than one byte past it (#512).
const MAX_PDF_BYTES: u64 = 50 * 1024 * 1024;

/// Extract text content from a PDF file
///
/// Uses pdf-extract crate to extract text from PDF.
/// Returns the extracted text as a string.
///
/// # Arguments
/// * `file_path` - Path to the PDF file
pub fn extract_pdf_text<P: AsRef<Path>>(file_path: P) -> anyhow::Result<String> {
    extract_pdf_text_from_bytes(&read_pdf(file_path.as_ref())?)
}

/// The text [`extract_pdf_text`] gives, with the place where each page starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PagedText {
    pub(crate) text: String,
    /// The byte of `text` each page starts at, in page order.
    pub(crate) page_starts: Vec<usize>,
}

/// Extract the text of a PDF file with its pages. The text is read in one go, as
/// [`extract_pdf_text`] reads it: page by page, a line could be cut in two.
pub(crate) fn extract_paged_pdf_text(file_path: &Path) -> anyhow::Result<PagedText> {
    paged_text(&read_pdf(file_path)?).context("Failed to extract PDF text")
}

fn paged_text(bytes: &[u8]) -> Result<PagedText, pdf_extract::OutputError> {
    let mut document = pdf_extract::Document::load_mem(bytes)?;
    if document.is_encrypted() {
        document.decrypt("")?;
    }
    let text = SharedText::default();
    let mut page_starts = Vec::new();
    {
        let mut output = pdf_extract::PlainTextOutput::new(text.clone());
        for page in document.get_pages().into_keys() {
            page_starts.push(text.0.borrow().len());
            pdf_extract::output_doc_page(&document, &mut output, page)?;
        }
    }
    Ok(PagedText {
        text: text.0.take(),
        page_starts,
    })
}

/// A text read while the extraction still writes it.
#[derive(Clone, Default)]
struct SharedText(Rc<RefCell<String>>);

impl fmt::Write for SharedText {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        self.0.borrow_mut().push_str(text);
        Ok(())
    }
}

impl pdf_extract::ConvertToFmt for SharedText {
    type Writer = Self;
    fn convert(self) -> Self {
        self
    }
}

/// What `read` gives of a PDF file, read off the async runtime. The library panics on some
/// files: a reading that did not end is an unreadable PDF, not a command that never
/// answers (#1165).
pub(crate) async fn read_apart<T: Send + 'static>(
    file_path: &Path,
    read: fn(&Path) -> anyhow::Result<T>,
) -> anyhow::Result<T> {
    let path = file_path.to_path_buf();
    tokio::task::spawn_blocking(move || read(&path))
        .await
        .unwrap_or_else(|stopped| {
            Err(anyhow::Error::from(stopped).context("The PDF reading did not end"))
        })
}

/// The bytes of a PDF file, refused above the size cap.
fn read_pdf(file_path: &Path) -> anyhow::Result<Vec<u8>> {
    if !file_path.exists() {
        return Err(anyhow!("File not found"));
    }

    if !(file_path.extension()).is_some_and(|extension| extension.eq_ignore_ascii_case("pdf")) {
        return Err(anyhow!("File is not a PDF"));
    }

    // Read at most one byte past the cap: a file growing meanwhile is still caught.
    let mut bytes = Vec::new();
    fs::File::open(file_path)
        .and_then(|file| file.take(MAX_PDF_BYTES + 1).read_to_end(&mut bytes))
        .context("Failed to read the file")?;
    if bytes.len() as u64 > MAX_PDF_BYTES {
        return Err(
            anyhow::Error::from(io::Error::from(io::ErrorKind::FileTooLarge))
                .context("The file is above the PDF size cap"),
        );
    }

    Ok(bytes)
}

/// What kind of failure an extraction error is, for a log: an I/O kind, or the
/// file not being readable as a PDF — never the error's text, which can carry a
/// fragment of the file (DEBT-061).
pub fn failure_kind(e: &anyhow::Error) -> String {
    match e.root_cause().downcast_ref::<std::io::Error>() {
        Some(io) => format!("io:{:?}", io.kind()),
        None => "not_a_readable_pdf".to_string(),
    }
}

/// Extract text content from PDF bytes
///
/// Uses pdf-extract crate to extract text from PDF bytes.
/// Returns the extracted text as a string.
///
/// # Arguments
/// * `bytes` - PDF file content as bytes
pub fn extract_pdf_text_from_bytes(bytes: &[u8]) -> anyhow::Result<String> {
    if bytes.is_empty() {
        return Err(anyhow!("PDF file is empty"));
    }

    pdf_extract::extract_text_from_mem(bytes).context("Failed to extract PDF text")
}

/// A PDF of one page whose font has an encoding the library panics on.
#[cfg(test)]
pub(crate) fn pdf_the_library_panics_on() -> Vec<u8> {
    let text = "BT /F1 12 Tf 50 50 Td <0041> Tj ET";
    let objects = [
        "<</Type/Catalog/Pages 2 0 R>>".to_string(),
        "<</Type/Pages/Kids[3 0 R]/Count 1/MediaBox[0 0 200 200]>>".to_string(),
        "<</Type/Page/Parent 2 0 R/Resources<</Font<</F1 4 0 R>>>>/Contents 5 0 R>>".to_string(),
        "<</Type/Font/Subtype/Type0/BaseFont/Arial/Encoding/UniGB-UCS2-H\
         /DescendantFonts[6 0 R]>>"
            .to_string(),
        format!("<</Length {}>>\nstream\n{text}\nendstream", text.len()),
        "<</Type/Font/Subtype/CIDFontType2/BaseFont/Arial/DW 1000/FontDescriptor 7 0 R\
         /CIDSystemInfo<</Registry(Adobe)/Ordering(GB1)/Supplement 0>>>>"
            .to_string(),
        "<</Type/FontDescriptor/FontName/Arial/Flags 4>>".to_string(),
    ];
    let mut pdf = "%PDF-1.4\n".to_string();
    let mut entries = String::new();
    for (number, object) in (1..).zip(&objects) {
        entries += &format!("{:010} 00000 n \n", pdf.len());
        pdf += &format!("{number} 0 obj\n{object}\nendobj\n");
    }
    let xref = pdf.len();
    pdf += &format!(
        "xref\n0 8\n0000000000 65535 f \n{entries}trailer<</Size 8/Root 1 0 R>>\n\
         startxref\n{xref}\n%%EOF"
    );
    pdf.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_1165_a_reading_that_panics_is_an_unreadable_pdf() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("statement.pdf");
        std::fs::write(&path, pdf_the_library_panics_on()).unwrap();

        let text = read_apart(&path, |pdf| extract_pdf_text(pdf)).await;
        let paged = read_apart(&path, extract_paged_pdf_text).await;

        for err in [text.expect_err("panics"), paged.expect_err("panics")] {
            let cause = err.downcast_ref::<tokio::task::JoinError>();
            assert!(cause.is_some_and(|stopped| stopped.is_panic()), "{err}");
            assert_eq!(failure_kind(&err), "not_a_readable_pdf");
        }
    }

    #[test]
    fn debt_061_no_extraction_error_names_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let not_pdf = dir.path().join("someone-statement.txt");
        std::fs::write(&not_pdf, b"x").unwrap();
        let unreadable = dir.path().join("someone-statement.pdf");
        std::fs::create_dir(&unreadable).unwrap(); // a directory cannot be read as a file
        for path in [dir.path().join("someone-missing.pdf"), not_pdf, unreadable] {
            let err = format!("{:#}", extract_pdf_text(&path).expect_err("must fail"));
            assert!(!err.contains("someone"), "{err}");
        }
    }

    /// One line on each page, all at the same height.
    fn three_pages() -> Vec<u8> {
        use printpdf::*;
        let font = ParsedFont::from_bytes(
            include_bytes!("../../../resources/fonts/Roboto-Regular.ttf"),
            0,
            &mut Vec::new(),
        )
        .unwrap();
        let mut doc = PdfDocument::new("pages");
        let font = PdfFontHandle::External(doc.add_font(&font));
        let page = |text: &str| {
            let ops = vec![
                Op::StartTextSection,
                Op::SetTextCursor {
                    pos: Point::new(Mm(20.0), Mm(200.0)),
                },
                Op::SetFont {
                    font: font.clone(),
                    size: Pt(9.0),
                },
                Op::ShowText {
                    items: vec![TextItem::Text(text.to_string())],
                },
                Op::EndTextSection,
            ];
            PdfPage::new(Mm(210.0), Mm(297.0), ops)
        };
        let pages = ["un", "deux", "trois"].map(page).to_vec();
        doc.with_pages(pages)
            .save(&PdfSaveOptions::default(), &mut Vec::new())
    }

    #[test]
    fn asc_040_the_paged_text_is_the_text_the_import_reads() {
        let bytes = three_pages();
        let paged = paged_text(&bytes).unwrap();
        let read_by_the_import = extract_pdf_text_from_bytes(&bytes).unwrap();
        assert_eq!(paged.text, read_by_the_import);
        let ends = [&paged.page_starts[1..], &[paged.text.len()]].concat();
        let pages: Vec<&str> = (paged.page_starts.iter())
            .zip(ends)
            .map(|(start, end)| paged.text[*start..end].trim())
            .collect();
        assert_eq!(pages, ["un", "deux", "trois"]);
    }

    #[test]
    fn debt_061_a_failure_kind_is_a_fixed_word() {
        let dir = tempfile::tempdir().unwrap();
        let unreadable = dir.path().join("x.pdf");
        std::fs::create_dir(&unreadable).unwrap();
        let read = extract_pdf_text(&unreadable).expect_err("a directory");
        assert!(
            failure_kind(&read).starts_with("io:"),
            "{}",
            failure_kind(&read)
        );
        let garbage = extract_pdf_text_from_bytes(b"not a pdf").expect_err("garbage");
        assert_eq!(failure_kind(&garbage), "not_a_readable_pdf");
    }

    #[test]
    fn test_extract_pdf_text_file_above_the_cap_is_refused_before_it_is_read() {
        let dir = tempfile::tempdir().unwrap();
        let big = dir.path().join("big.pdf");
        std::fs::File::create(&big)
            .unwrap()
            .set_len(MAX_PDF_BYTES + 1)
            .unwrap();

        let err = extract_pdf_text(&big).expect_err("above the cap");

        assert_eq!(failure_kind(&err), "io:FileTooLarge");
    }

    #[test]
    fn test_extract_pdf_text_file_not_found() {
        let err = extract_pdf_text("/nonexistent/file.pdf")
            .expect_err("expected file-not-found error")
            .to_string();
        assert!(err.contains("File not found"));
    }

    #[test]
    fn test_extract_pdf_text_invalid_extension() {
        use std::io::Write;
        let mut temp_file = tempfile::NamedTempFile::new().unwrap();
        temp_file.write_all(b"test").unwrap();

        let err = extract_pdf_text(temp_file.path())
            .expect_err("expected not-a-PDF error")
            .to_string();
        assert!(err.contains("File is not a PDF"));
    }

    /// #1130 — a name in capitals is a PDF's too.
    #[test]
    fn the_case_of_the_extension_does_not_matter() {
        let statement = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/fund_pdf/unparsed_line_present.pdf");
        let expected = extract_pdf_text(&statement).unwrap();
        let dir = tempfile::tempdir().unwrap();
        for name in ["STATEMENT.PDF", "Statement.Pdf"] {
            let renamed = dir.path().join(name);
            fs::copy(&statement, &renamed).unwrap();

            let read = extract_pdf_text(&renamed).unwrap();
            assert_eq!(read, expected, "{name}");
        }
    }
}
