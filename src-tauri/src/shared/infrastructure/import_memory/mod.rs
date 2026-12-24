//! What the imports remember: the procedure type chosen for an amount of the Excel workbook
//! (EXI-230) and the fund chosen for a label of the bank statement (BAS-035).
//!
//! Support tables (ADR-011): they name objects of the contexts without a foreign key. A row
//! whose procedure type or fund is gone is filtered out when read, and removed at the next
//! start; a bank account takes its labels with it.

mod amount_types;
mod cleanup;
mod label_funds;

pub use amount_types::{
    ExcelAmountMapping, ExcelAmountMappingRepository, SaveExcelAmountMappingRequest,
    SqliteExcelAmountMappingRepository,
};
pub use cleanup::forget_what_names_nothing;
#[cfg(test)]
pub use label_funds::MockBankFundLabelMappingRepository;
pub use label_funds::{
    BankFundLabelMapping, BankFundLabelMappingRepository, SqliteBankFundLabelMappingRepository,
};
