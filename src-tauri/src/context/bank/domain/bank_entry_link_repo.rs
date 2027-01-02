/// Repository for junction tables linking bank transfers to fund groups and procedures.
/// Operates on IDs only — no cross-context domain objects.
#[cfg_attr(test, mockall::automock)]
#[async_trait::async_trait]
pub trait BankEntryLinkRepository: Send + Sync {
    /// Get fund payment group IDs linked to a bank transfer
    async fn get_fund_group_ids(&self, bank_transfer_id: &str) -> anyhow::Result<Vec<String>>;

    /// BSM-060 — how many fund payment groups each bank transfer settles, for the
    /// transfers that settle at least one.
    async fn count_fund_groups_per_transfer(&self) -> anyhow::Result<Vec<(String, u32)>>;

    /// Get the bank transfer ID linked to a fund payment group (if any)
    async fn get_transfer_for_fund_group(
        &self,
        fund_payment_group_id: &str,
    ) -> anyhow::Result<Option<String>>;

    /// EXI-164 — each of these groups a bank entry settles, with that entry: (group, entry).
    async fn find_entries_of_fund_groups(
        &self,
        group_ids: &[String],
    ) -> anyhow::Result<Vec<(String, String)>>;

    /// EXI-164 — each of these procedures a bank entry pays, with that entry:
    /// (procedure, entry).
    async fn find_entries_of_procedures(
        &self,
        procedure_ids: &[String],
    ) -> anyhow::Result<Vec<(String, String)>>;

    /// PRO-361 — the cash payments that pay one procedure and no other, as (procedure,
    /// entry): all of them, or that of one procedure.
    async fn find_own_cash_payments<'a>(
        &self,
        procedure_id: Option<&'a str>,
    ) -> anyhow::Result<Vec<(String, String)>>;

    /// Get procedure IDs linked to a bank transfer
    async fn get_procedure_ids(&self, bank_transfer_id: &str) -> anyhow::Result<Vec<String>>;
}
