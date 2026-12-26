//! The PDF of an anonymised copy (IFC-066): the lines of the copy, page by page, so that
//! the import reads what it read in the statement (ASC-040).

use anyhow::{Context, Result};
use patient_manager_app::use_cases::fund_payment_reconciliation::statement_copy::file::page_heading;
use printpdf::{Mm, ParsedFont, PdfDocument, PdfFontHandle, PdfPage, PdfSaveOptions};
use std::path::Path;

use super::writer::{
    atomic_write_bytes, text_ops, FONT_REGULAR, FONT_SIZE_PT, LINE_STEP, MARGIN_X, PAGE_W,
};

const MARGIN_Y: f32 = 20.0;

/// Reads the copy at `copy_path` and writes its PDF at `pdf_path`.
pub fn write_pdf_of_copy(copy_path: &Path, pdf_path: &Path) -> Result<()> {
    refuse_repository(pdf_path)?;
    let copy = std::fs::read_to_string(copy_path)
        .with_context(|| format!("read the copy {}", copy_path.display()))?;
    let pages = pages_of(&copy);
    anyhow::ensure!(!pages.is_empty(), "no page in the copy");
    atomic_write_bytes(pdf_path, &render(&pages)?)?;
    println!("wrote {}", pdf_path.display());
    Ok(())
}

/// IFC-067 — a copy keeps real dates and amounts: its PDF stays out of the repository.
fn refuse_repository(pdf_path: &Path) -> Result<()> {
    let repository = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .context("the repository's folder")?
        .canonicalize()?;
    let folder = std::path::absolute(pdf_path)?
        .parent()
        .context("a PDF path has a folder")?
        .canonicalize()
        .context("the folder of the PDF must exist")?;
    anyhow::ensure!(
        !folder.starts_with(&repository),
        "the PDF of a copy is not written inside the repository"
    );
    Ok(())
}

/// The third part of the file (ASC-035): what follows each page's heading.
fn pages_of(copy: &str) -> Vec<Vec<&str>> {
    let mut pages: Vec<Vec<&str>> = Vec::new();
    for line in copy.lines() {
        if line == page_heading(pages.len() as u32 + 1) {
            pages.push(Vec::new());
        } else if let Some(page) = pages.last_mut() {
            page.push(line);
        }
    }
    pages
}

fn render(pages: &[Vec<&str>]) -> Result<Vec<u8>> {
    let font = ParsedFont::from_bytes(FONT_REGULAR, 0, &mut Vec::new())
        .context("parse the font of the PDF")?;
    let mut doc = PdfDocument::new("statement copy");
    let font = PdfFontHandle::External(doc.add_font(&font));

    let mut is_lower = false;
    let pages = (pages.iter())
        .map(|lines| {
            // The extraction joins two lines written at the same height, on two pages even:
            // one page with text in two starts half a line lower.
            let top = MARGIN_Y + if is_lower { LINE_STEP / 2.0 } else { 0.0 };
            is_lower ^= !lines.is_empty();
            let height = top + LINE_STEP * lines.len() as f32 + MARGIN_Y;
            let ops = (lines.iter().zip(0u16..))
                .flat_map(|(line, position)| {
                    let y = height - top - LINE_STEP * f32::from(position);
                    text_ops(&font, FONT_SIZE_PT, MARGIN_X, y, line)
                })
                .collect();
            PdfPage::new(PAGE_W, Mm(height), ops)
        })
        .collect();
    Ok(doc
        .with_pages(pages)
        .save(&PdfSaveOptions::default(), &mut Vec::new()))
}
