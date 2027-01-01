/// Bank manual match use case
///
/// Handles creating, updating, and deleting bank transfers with manual
/// selection of fund payment groups (FUND) or procedures (direct payments).
#[cfg(feature = "app")]
mod api;
mod candidates;
mod direct_payment;
mod error;
mod fund_wire;
mod orchestrator;
mod queries;
mod sqlx_uow;
mod uow;

#[cfg(feature = "app")]
pub use api::*;
pub use error::{BankManualMatchError, BankManualMatchTask};
pub use orchestrator::{
    BankEntryEdit, BankManualMatchOrchestrator, BankManualMatchResult,
    DirectPaymentProcedureCandidate, FundGroupCandidate, FundWireProcedureCandidate,
    FundWireSettlement,
};
pub use uow::{BankEntryOperation, BankEntryTransactionManager, BankEntryUnitOfWork};
