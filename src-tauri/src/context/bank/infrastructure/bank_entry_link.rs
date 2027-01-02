use anyhow::Context;
use sqlx::SqlitePool;
use uuid::Uuid;

use super::bank_entry::transfer_type_to_str;
use crate::context::bank::{BankEntryLinkRepository, BankEntryType};

pub struct SqliteBankEntryLinkRepository {
    pool: SqlitePool,
}

impl SqliteBankEntryLinkRepository {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    // The row writers, on the caller's connection: a unit of work calls them (ADR-003).

    pub async fn link_fund_groups_in(
        conn: &mut sqlx::SqliteConnection,
        bank_transfer_id: &str,
        group_ids: &[String],
    ) -> anyhow::Result<()> {
        for group_id in group_ids {
            let id = Uuid::new_v4().to_string();
            sqlx::query!(
                r#"
                INSERT INTO bank_transfer_fund_group_link (id, bank_transfer_id, fund_payment_group_id)
                VALUES ($1, $2, $3)
                "#,
                id,
                bank_transfer_id,
                group_id,
            )
            .execute(&mut *conn)
            .await
            .context("Failed to insert bank_transfer_fund_group_link")?;
        }
        Ok(())
    }

    pub async fn link_procedures_in(
        conn: &mut sqlx::SqliteConnection,
        bank_transfer_id: &str,
        procedure_ids: &[String],
    ) -> anyhow::Result<()> {
        for procedure_id in procedure_ids {
            let id = Uuid::new_v4().to_string();
            sqlx::query!(
                r#"
                INSERT INTO bank_transfer_procedure_link (id, bank_transfer_id, procedure_id)
                VALUES ($1, $2, $3)
                "#,
                id,
                bank_transfer_id,
                procedure_id,
            )
            .execute(&mut *conn)
            .await
            .context("Failed to insert bank_transfer_procedure_link")?;
        }
        Ok(())
    }

    pub async fn unlink_all_fund_groups_in(
        conn: &mut sqlx::SqliteConnection,
        bank_transfer_id: &str,
    ) -> anyhow::Result<()> {
        sqlx::query!(
            r#"DELETE FROM bank_transfer_fund_group_link WHERE bank_transfer_id = ?"#,
            bank_transfer_id,
        )
        .execute(&mut *conn)
        .await
        .context("Failed to delete fund group links")?;
        Ok(())
    }

    pub async fn unlink_all_procedures_in(
        conn: &mut sqlx::SqliteConnection,
        bank_transfer_id: &str,
    ) -> anyhow::Result<()> {
        sqlx::query!(
            r#"DELETE FROM bank_transfer_procedure_link WHERE bank_transfer_id = ?"#,
            bank_transfer_id,
        )
        .execute(&mut *conn)
        .await
        .context("Failed to delete procedure links")?;
        Ok(())
    }
}

#[async_trait::async_trait]
impl BankEntryLinkRepository for SqliteBankEntryLinkRepository {
    async fn count_fund_groups_per_transfer(&self) -> anyhow::Result<Vec<(String, u32)>> {
        let rows = sqlx::query!(
            r#"
            SELECT bank_transfer_id, COUNT(*) AS "group_count!: i64"
            FROM bank_transfer_fund_group_link
            GROUP BY bank_transfer_id
            "#,
        )
        .fetch_all(&self.pool)
        .await
        .context("Failed to count fund group links")?;

        rows.into_iter()
            .map(|r| Ok((r.bank_transfer_id, u32::try_from(r.group_count)?)))
            .collect()
    }

    async fn get_fund_group_ids(&self, bank_transfer_id: &str) -> anyhow::Result<Vec<String>> {
        let rows = sqlx::query!(
            r#"
            SELECT fund_payment_group_id
            FROM bank_transfer_fund_group_link
            WHERE bank_transfer_id = $1
            "#,
            bank_transfer_id,
        )
        .fetch_all(&self.pool)
        .await
        .context("Failed to read fund group links")?;

        Ok(rows.into_iter().map(|r| r.fund_payment_group_id).collect())
    }

    async fn get_transfer_for_fund_group(
        &self,
        fund_payment_group_id: &str,
    ) -> anyhow::Result<Option<String>> {
        let row = sqlx::query!(
            r#"
            SELECT bank_transfer_id
            FROM bank_transfer_fund_group_link
            WHERE fund_payment_group_id = $1
            LIMIT 1
            "#,
            fund_payment_group_id,
        )
        .fetch_optional(&self.pool)
        .await
        .context("Failed to read transfer for fund group")?;

        Ok(row.map(|r| r.bank_transfer_id))
    }

    async fn find_entries_of_fund_groups(
        &self,
        group_ids: &[String],
    ) -> anyhow::Result<Vec<(String, String)>> {
        let ids = serde_json::to_string(group_ids).context("Failed to list the groups")?;
        let rows = sqlx::query!(
            r#"
            SELECT fund_payment_group_id, bank_transfer_id
            FROM bank_transfer_fund_group_link
            WHERE fund_payment_group_id IN (SELECT value FROM json_each($1))
            "#,
            ids,
        )
        .fetch_all(&self.pool)
        .await
        .context("Failed to read the transfers of fund groups")?;
        Ok(rows
            .into_iter()
            .map(|r| (r.fund_payment_group_id, r.bank_transfer_id))
            .collect())
    }

    async fn find_entries_of_procedures(
        &self,
        procedure_ids: &[String],
    ) -> anyhow::Result<Vec<(String, String)>> {
        let ids = serde_json::to_string(procedure_ids).context("Failed to list the procedures")?;
        let rows = sqlx::query!(
            r#"
            SELECT procedure_id, bank_transfer_id
            FROM bank_transfer_procedure_link
            WHERE procedure_id IN (SELECT value FROM json_each($1))
            "#,
            ids,
        )
        .fetch_all(&self.pool)
        .await
        .context("Failed to read the transfers of procedures")?;
        Ok(rows
            .into_iter()
            .map(|r| (r.procedure_id, r.bank_transfer_id))
            .collect())
    }

    async fn find_own_cash_payments<'a>(
        &self,
        procedure_id: Option<&'a str>,
    ) -> anyhow::Result<Vec<(String, String)>> {
        let cash = transfer_type_to_str(BankEntryType::PatientCash);
        let rows = sqlx::query!(
            r#"
            SELECT MIN(l.procedure_id) AS "procedure_id!: String",
                   l.bank_transfer_id AS "bank_transfer_id!: String"
            FROM bank_transfer_procedure_link l
            JOIN bank_transfer t ON t.id = l.bank_transfer_id
            WHERE t.transfer_type = $1
            GROUP BY l.bank_transfer_id
            HAVING COUNT(*) = 1 AND ($2 IS NULL OR MIN(l.procedure_id) = $2)
            "#,
            cash,
            procedure_id,
        )
        .fetch_all(&self.pool)
        .await
        .context("Failed to read the procedures' own cash payments")?;
        Ok(rows
            .into_iter()
            .map(|r| (r.procedure_id, r.bank_transfer_id))
            .collect())
    }

    async fn get_procedure_ids(&self, bank_transfer_id: &str) -> anyhow::Result<Vec<String>> {
        let rows = sqlx::query!(
            r#"
            SELECT procedure_id
            FROM bank_transfer_procedure_link
            WHERE bank_transfer_id = $1
            "#,
            bank_transfer_id,
        )
        .fetch_all(&self.pool)
        .await
        .context("Failed to read procedure links")?;

        Ok(rows.into_iter().map(|r| r.procedure_id).collect())
    }
}

#[cfg(test)]
#[path = "bank_entry_link_tests.rs"]
mod tests;
