#[cfg(feature = "app")]
mod api;
pub mod bank_pdf_codec;
mod error;
mod fund_suggestion;
mod label_mapping_repo;
mod label_rows;
mod orchestrator;
pub mod parser;
mod recap;
pub mod reconciliation;
mod sqlx_uow;
mod uow;
mod validation;

#[cfg(feature = "app")]
pub use api::*;
pub use bank_pdf_codec::{BankStatementCreditLine, BankStatementParseResult};
pub use error::{BankStatementReconciliationError, BankStatementReconciliationTask};
pub use label_mapping_repo::{
    BankFundLabelMapping, BankFundLabelMappingRepository, SqliteBankFundLabelMappingRepository,
};
pub use label_rows::LabelRow;
pub use orchestrator::*;
pub use recap::{BankStatementPartlyPaidLine, BankStatementRecap};
pub use reconciliation::{
    BankStatementCandidate, BankStatementCorrection, BankStatementLine, BankStatementLineStatus,
    BankStatementReconciliation, FundAssignment,
};
pub use uow::{
    StatementValidationOperation, StatementValidationTransactionManager,
    StatementValidationUnitOfWork,
};
pub use validation::LabelAssignment;
