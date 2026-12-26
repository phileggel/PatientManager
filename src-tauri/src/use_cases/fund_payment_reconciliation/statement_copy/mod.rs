//! The anonymised copy of a statement (ASC): its names and numbers replaced, what is not
//! recognised masked, checked against the database before it is shown.

/// The copy of a statement's text, line by line (ASC-010 to ASC-023).
mod copy;
/// The text file a copy is saved as (ASC-035).
pub mod file;
/// The check of a copy against the database (ASC-030, ASC-034).
mod guard;
/// The invented values that stand for the real ones (ASC-011 to ASC-014).
mod replacements;
/// Preparing a copy, then saving the one that passed the check.
mod service;

pub use guard::{RealDataKind, RealDataPlace};
pub use service::{CopiedLine, StatementCopy, StatementCopyService};

/// What the database holds that a copy must not (ASC-013, ASC-030).
#[derive(Debug, Default)]
struct KnownData {
    patient_names: Vec<String>,
    ssns: Vec<String>,
    fund_identifiers: Vec<String>,
}
