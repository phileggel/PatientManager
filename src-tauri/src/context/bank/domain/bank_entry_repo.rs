use crate::context::bank::BankEntry;

/// BankEntryRepository trait defines the contract for bank transfer data access
#[cfg_attr(test, mockall::automock)]
#[async_trait::async_trait]
pub trait BankEntryRepository: Send + Sync {
    /// Read a single transfer by ID with bank account info
    async fn read_transfer(&self, id: &str) -> anyhow::Result<Option<BankEntry>>;

    /// Read all transfers with bank account info
    async fn read_all_transfers(&self) -> anyhow::Result<Vec<BankEntry>>;
}
