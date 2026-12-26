use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde::Serialize;
use specta::Type;

use super::super::error::StatementCopyError;
use super::copy::{copy_statement, CopiedStatement};
use super::guard::real_data_places;
use super::{file, KnownData};
use crate::context::fund::FundRepository;
use crate::context::patient::PatientRepository;
use crate::shared::logger::BACKEND;
use crate::shared::pdf_extractor::{self, PagedText};
use crate::shared::secure_path;

/// A line the import could not read, at its place in the statement (ASC-021).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct CopiedLine {
    pub page: u32,
    pub line: u32,
    pub text: String,
}

/// What the window shows of a copy before it is saved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct StatementCopy {
    /// ASC-023
    pub read_count: u32,
    pub unread_lines: Vec<CopiedLine>,
    /// The text of the copy, line by line.
    pub lines: Vec<String>,
}

impl From<&CopiedStatement> for StatementCopy {
    fn from(copy: &CopiedStatement) -> Self {
        Self {
            read_count: copy.read_count,
            unread_lines: (copy.unread())
                .map(|line| CopiedLine {
                    page: line.page,
                    line: line.line,
                    text: line.text.clone(),
                })
                .collect(),
            lines: copy.lines.iter().map(|line| line.text.clone()).collect(),
        }
    }
}

/// The copy that may be saved, and the number of the preparation it comes from.
#[derive(Default)]
struct Held {
    preparation: u64,
    copy: Option<CopiedStatement>,
}

/// Prepares a copy, and saves the one it prepared last. The copy stays here between the
/// two, so that nothing but a text that passed the check is ever written (ASC-030).
pub struct StatementCopyService {
    patients: Arc<dyn PatientRepository>,
    funds: Arc<dyn FundRepository>,
    held: Mutex<Held>,
}

impl StatementCopyService {
    pub fn new(patients: Arc<dyn PatientRepository>, funds: Arc<dyn FundRepository>) -> Self {
        Self {
            patients,
            funds,
            held: Mutex::default(),
        }
    }

    /// Copies the PDF at `pdf_path`, already validated by the command.
    pub async fn prepare(&self, pdf_path: &Path) -> Result<StatementCopy, StatementCopyError> {
        let preparation = self.start_over();
        let statement = read_statement(pdf_path).await?;
        let known = self.known_data().await?;
        let copy = copy_statement(&statement, &known)?;

        let places = real_data_places(&copy, &known);
        // ASC-033 — these numbers, and nothing else.
        tracing::info!(
            target: BACKEND,
            read = copy.read_count,
            unread = copy.unread().count(),
            refused_places = places.len(),
            "Statement copy prepared"
        );
        if !places.is_empty() {
            return Err(StatementCopyError::HoldsRealData { places });
        }
        let shown = StatementCopy::from(&copy);
        self.hold(preparation, Some(copy));
        Ok(shown)
    }

    /// ASC-032, ASC-035 — writes the copy to `dest_path`, already validated by the command.
    /// A copy that could not be written can be saved elsewhere.
    pub async fn save(&self, dest_path: &Path) -> Result<(), StatementCopyError> {
        let (preparation, text) = {
            let held = self.held();
            let copy = held.copy.as_ref().ok_or(StatementCopyError::CopyFailed)?;
            (held.preparation, file::render(copy))
        };
        let dest = dest_path.to_path_buf();
        tokio::task::spawn_blocking(move || {
            secure_path::write_replacing(&dest, |file| {
                std::io::Write::write_all(file, text.as_bytes())
            })
        })
        .await
        .unwrap_or_else(|joined| Err(std::io::Error::other(joined)))
        .map_err(|e| {
            tracing::error!(target: BACKEND, kind = ?e.kind(), "Failed to write the statement copy");
            StatementCopyError::CopyFailed
        })?;
        self.hold(preparation, None);
        Ok(())
    }

    /// ASC-014 — the copy is given up, the one still being prepared too.
    pub fn discard(&self) {
        self.start_over();
    }

    fn held(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Holds nothing any more, and gives the number of the preparation that starts.
    fn start_over(&self) -> u64 {
        let mut held = self.held();
        held.preparation += 1;
        held.copy = None;
        held.preparation
    }

    /// What a preparation gives, unless another one started since or it was given up.
    fn hold(&self, preparation: u64, copy: Option<CopiedStatement>) {
        let mut held = self.held();
        if held.preparation == preparation {
            held.copy = copy;
        }
    }

    async fn known_data(&self) -> Result<KnownData, StatementCopyError> {
        let failed = |e: anyhow::Error| {
            tracing::error!(target: BACKEND, err = ?e, "Failed to read what a statement copy is checked against");
            StatementCopyError::DatabaseError
        };
        let patients = self.patients.read_all_patients().await.map_err(failed)?;
        let funds = self.funds.read_all_funds().await.map_err(failed)?;
        let (names, ssns): (Vec<_>, Vec<_>) = (patients.into_iter())
            .map(|patient| (patient.name, patient.ssn))
            .unzip();
        Ok(KnownData {
            patient_names: names.into_iter().flatten().collect(),
            ssns: ssns.into_iter().flatten().collect(),
            fund_identifiers: funds.into_iter().map(|fund| fund.fund_identifier).collect(),
        })
    }
}

async fn read_statement(pdf_path: &Path) -> Result<PagedText, StatementCopyError> {
    let path = pdf_path.to_path_buf();
    tokio::task::spawn_blocking(move || pdf_extractor::extract_paged_pdf_text(&path))
        .await
        .unwrap_or_else(|joined| Err(joined.into()))
        .map_err(|e| {
            tracing::error!(target: BACKEND, kind = %pdf_extractor::failure_kind(&e), "PDF text extraction failed");
            StatementCopyError::PdfExtractionFailed
        })
}

#[cfg(test)]
#[path = "service_tests.rs"]
mod tests;
