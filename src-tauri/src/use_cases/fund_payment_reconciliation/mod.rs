/// Reconciliation module for PDF payment statement processing
///
/// Architecture (organized by responsibility):
/// - core/: Pure matching algorithm (processor.rs) and types (InternalAmount)
/// - parsing/: PDF extraction, text parsing, and date utilities
/// - data/: Database access and caching (pool builder, fund cache)
/// - reconciliation/: Matching orchestration (passes, anomaly detection, perfect match checking)
/// - output/: Result transformations (CSV export, candidate grouping)
mod core;
mod data;
mod output;
pub mod parsing;
mod reconciliation;

// IFC codec — public surface of the fund-PDF import contract
// (IFC-060, IFC-024). Holds the typed contract (`PdfParseResult` and
// sub-types) plus data-mapping constants (total-line markers, date-range
// separator, currency suffix) that the parser scans for and the dev
// fixture generator emits. Sibling to `excel_codec.rs` under
// `use_cases/excel_import/` per IFC-023 — independent, no shared
// abstraction.
pub mod fund_pdf_codec;

// Public API layer
#[cfg(feature = "app")]
pub mod api;
/// Creating the procedure of a line not found, or those of its split (FPA-250 to FPA-259).
mod create_corrections;
/// Types the core and the command adapters both use (B47).
mod dto;
pub mod error;
/// What a log may say of a fund label read from a statement.
mod fund_label;
/// Finding or creating the fund a label names (FPA-055 to FPA-057, FPA-260).
mod fund_resolution;
/// Whether the procedures of a line settle it (FPA-301 to FPA-304).
mod line_check;
/// Linking a procedure to a line, or a negative line to its source (FPA-240 to FPA-246).
mod link_corrections;
/// The procedure a negative line finds already there (FPA-041).
mod negative_lines;
pub mod orchestrator;
/// The latest procedure of the patients a validation creates procedures for (PRO-262).
mod patient_tracking;
/// What a negative line may take back (FPA-161, FPA-244).
mod refund_sources;
pub mod service;
/// Splitting one PDF line into several procedures (FPA-255 to FPA-258).
mod split;
/// The validation's unit of work over SQLite (ADR-003).
mod sqlx_uow;
/// Who holds the SSN of a line no procedure was found for (FPA-247).
mod ssn_holders;
/// The anonymised copy of a statement, saved for support (ASC).
pub mod statement_copy;
/// The groups of the PDF that could not be read (FPA-073).
mod unread_groups;
/// The validation's unit of work, as the orchestrator sees it (FPA-076).
mod uow;
/// What a validation will write, decided before the first write (FPA-076).
mod validation_plan;

// Re-export commonly used types and services
#[cfg(feature = "app")]
pub use api::*;
pub use dto::*;
pub use error::{
    FundPaymentReconciliationError, FundPaymentReconciliationTask, StatementCopyError,
};
pub use orchestrator::FundPaymentReconciliationOrchestrator;
pub use output::statement_recap::{StatementPayment, StatementRecap};
pub use service::ReconciliationService;
pub use split::{read_split, SplitInvalidReason, SplitPart, SplitPartInvalidReason};
pub use uow::{
    StatementValidationOperation, StatementValidationTransactionManager,
    StatementValidationUnitOfWork,
};
