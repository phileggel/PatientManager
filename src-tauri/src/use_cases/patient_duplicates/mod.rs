//! Patient duplicates (PDU): list the patients that carry the same name or a close one, merge a
//! pair into one patient, or record that the two are different people. A patient recorded by hand
//! is compared with them first (PAT-021).
#[cfg(feature = "app")]
mod api;
mod close_names;
mod error;
mod orchestrator;
mod pairs;
mod recorded_already;
mod sqlx_uow;
mod uow;

#[cfg(feature = "app")]
pub use api::*;
pub use close_names::PairReason;
pub use error::{PatientDuplicatesError, PatientDuplicatesTask};
pub use orchestrator::PatientDuplicatesOrchestrator;
pub use pairs::{DuplicatePair, PatientSummary};
pub use uow::{PatientMergeOperation, PatientMergeTransactionManager, PatientMergeUnitOfWork};
