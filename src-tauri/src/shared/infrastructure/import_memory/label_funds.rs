use anyhow::Context;
use serde::{Deserialize, Serialize};
use specta::Type;
use sqlx::SqlitePool;
use uuid::Uuid;

use crate::shared::domain::folded_text::fold;

/// A mapping between a bank label (as seen on statements) and a fund
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct BankFundLabelMapping {
    pub id: String,
    pub bank_account_id: String,
    pub bank_label: String,
    pub fund_id: Option<String>,
}

/// Repository trait for bank fund label mappings
#[cfg_attr(test, mockall::automock)]
#[async_trait::async_trait]
pub trait BankFundLabelMappingRepository: Send + Sync {
    /// Find all mappings for a bank account
    async fn find_mappings_for_account(
        &self,
        bank_account_id: &str,
    ) -> anyhow::Result<Vec<BankFundLabelMapping>>;

    /// BAS-041, BAS-041A — every mapping, all accounts, ordered by account name then
    /// label, case and accents ignored.
    async fn find_all_mappings(&self) -> anyhow::Result<Vec<BankFundLabelMapping>>;

    /// BAS-042 — set a mapping's fund (`None` = rejected, BAS-030).
    /// `None` when no mapping has this id.
    async fn reassign_mapping(
        &self,
        id: &str,
        fund_id: Option<String>,
    ) -> anyhow::Result<Option<BankFundLabelMapping>>;

    /// BAS-043 — really delete a mapping; `false` when none has this id.
    async fn delete_mapping(&self, id: &str) -> anyhow::Result<bool>;
}

pub struct SqliteBankFundLabelMappingRepository {
    pool: SqlitePool,
}

impl SqliteBankFundLabelMappingRepository {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    /// BAS-035 — save a label's assignment, replacing the one saved before, on a connection
    /// the caller owns (ADR-003). An account deleted meanwhile refuses it: no label is saved
    /// for it (BAS-046).
    pub(crate) async fn save_in(
        conn: &mut sqlx::SqliteConnection,
        bank_account_id: &str,
        bank_label: &str,
        fund_id: Option<&str>,
    ) -> anyhow::Result<()> {
        let id = Uuid::new_v4().to_string();
        let result = sqlx::query!(
            r#"
            INSERT INTO bank_fund_label_mapping (id, bank_account_id, bank_label, fund_id)
            SELECT $1, $2, $3, $4
            WHERE EXISTS (SELECT 1 FROM bank_account WHERE id = $2)
            ON CONFLICT (bank_account_id, bank_label) DO UPDATE SET fund_id = excluded.fund_id
            "#,
            id,
            bank_account_id,
            bank_label,
            fund_id,
        )
        .execute(conn)
        .await
        .context("Failed to save label mapping")?;
        anyhow::ensure!(
            result.rows_affected() > 0,
            "No label mapping saved: the bank account is gone"
        );
        Ok(())
    }

    /// BAS-046 — really deletes the labels of an account, on the connection that deletes it.
    pub(crate) async fn delete_for_account_in(
        conn: &mut sqlx::SqliteConnection,
        bank_account_id: &str,
    ) -> anyhow::Result<()> {
        sqlx::query!(
            "DELETE FROM bank_fund_label_mapping WHERE bank_account_id = $1",
            bank_account_id,
        )
        .execute(conn)
        .await
        .context("Failed to delete the account's label mappings")?;
        Ok(())
    }

    /// BAS-041E — really deletes the labels whose fund is gone; answers how many. A rejected
    /// label, which has no fund, stays.
    pub(super) async fn delete_orphans(&self) -> anyhow::Result<u64> {
        let result = sqlx::query!(
            r#"
            DELETE FROM bank_fund_label_mapping
            WHERE fund_id IS NOT NULL
              AND NOT EXISTS (SELECT 1 FROM fund WHERE fund.id = fund_id)
            "#
        )
        .execute(&self.pool)
        .await
        .context("Failed to delete the label mappings of deleted funds")?;
        Ok(result.rows_affected())
    }
}

#[async_trait::async_trait]
impl BankFundLabelMappingRepository for SqliteBankFundLabelMappingRepository {
    async fn find_mappings_for_account(
        &self,
        bank_account_id: &str,
    ) -> anyhow::Result<Vec<BankFundLabelMapping>> {
        let rows = sqlx::query!(
            r#"
            SELECT id, bank_account_id, bank_label, fund_id
            FROM bank_fund_label_mapping
            WHERE bank_account_id = $1
              -- BAS-041D: a label whose fund is gone is unknown, so asked again
              AND (fund_id IS NULL OR EXISTS (SELECT 1 FROM fund WHERE fund.id = fund_id))
            "#,
            bank_account_id,
        )
        .fetch_all(&self.pool)
        .await
        .context("Failed to fetch label mappings")?;

        Ok(rows
            .into_iter()
            .map(|r| BankFundLabelMapping {
                id: r.id,
                bank_account_id: r.bank_account_id,
                bank_label: r.bank_label,
                fund_id: r.fund_id,
            })
            .collect())
    }

    async fn find_all_mappings(&self) -> anyhow::Result<Vec<BankFundLabelMapping>> {
        let mut rows = sqlx::query!(
            r#"
            SELECT m.id, m.bank_account_id, m.bank_label, m.fund_id, a.name AS account_name
            FROM bank_fund_label_mapping m
            JOIN bank_account a ON a.id = m.bank_account_id
            -- BAS-041D: a label whose fund is gone is left out of the list
            WHERE m.fund_id IS NULL OR EXISTS (SELECT 1 FROM fund WHERE fund.id = m.fund_id)
            "#,
        )
        .fetch_all(&self.pool)
        .await
        .context("Failed to fetch all label mappings")?;

        // The id decides between two accounts of one name, so that their labels never mix.
        rows.sort_by_cached_key(|r| {
            (
                fold(&r.account_name),
                r.bank_account_id.clone(),
                fold(&r.bank_label),
                r.bank_label.clone(),
            )
        });
        Ok(rows
            .into_iter()
            .map(|r| BankFundLabelMapping {
                id: r.id,
                bank_account_id: r.bank_account_id,
                bank_label: r.bank_label,
                fund_id: r.fund_id,
            })
            .collect())
    }

    async fn reassign_mapping(
        &self,
        id: &str,
        fund_id: Option<String>,
    ) -> anyhow::Result<Option<BankFundLabelMapping>> {
        let updated = sqlx::query!(
            r#"
            UPDATE bank_fund_label_mapping
            SET fund_id = $1
            WHERE id = $2
            RETURNING id AS "id!", bank_account_id AS "bank_account_id!", bank_label AS "bank_label!", fund_id AS "fund_id?"
            "#,
            fund_id,
            id,
        )
        .fetch_optional(&self.pool)
        .await
        .context("Failed to reassign label mapping")?;

        Ok(updated.map(|r| BankFundLabelMapping {
            id: r.id,
            bank_account_id: r.bank_account_id,
            bank_label: r.bank_label,
            fund_id: r.fund_id,
        }))
    }

    async fn delete_mapping(&self, id: &str) -> anyhow::Result<bool> {
        let result = sqlx::query!("DELETE FROM bank_fund_label_mapping WHERE id = $1", id,)
            .execute(&self.pool)
            .await
            .context("Failed to delete label mapping")?;

        Ok(result.rows_affected() > 0)
    }
}

#[cfg(test)]
mod tests {
    use sqlx::sqlite::SqlitePoolOptions;

    use super::*;

    async fn setup_test_repo() -> (SqliteBankFundLabelMappingRepository, SqlitePool) {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .expect("Failed to connect to in-memory database");

        sqlx::migrate!("./migrations")
            .run(&pool)
            .await
            .expect("Failed to run migrations");

        let repo = SqliteBankFundLabelMappingRepository::new(pool.clone());
        (repo, pool)
    }

    async fn create_test_bank_account(pool: &SqlitePool) -> String {
        let id = Uuid::new_v4().to_string();
        sqlx::query!(
            "INSERT INTO bank_account (id, name) VALUES ($1, 'Test Account')",
            id,
        )
        .execute(pool)
        .await
        .expect("Failed to create test bank account");
        id
    }

    async fn save(
        pool: &SqlitePool,
        account: &str,
        bank_label: &str,
        fund_id: Option<&str>,
    ) -> BankFundLabelMapping {
        let mut conn = pool.acquire().await.expect("a connection");
        SqliteBankFundLabelMappingRepository::save_in(&mut conn, account, bank_label, fund_id)
            .await
            .expect("saved");
        drop(conn);
        SqliteBankFundLabelMappingRepository::new(pool.clone())
            .find_mappings_for_account(account)
            .await
            .expect("the account's labels")
            .into_iter()
            .find(|mapping| mapping.bank_label == bank_label)
            .expect("the saved label")
    }

    async fn create_test_fund(pool: &SqlitePool) -> String {
        let id = Uuid::new_v4().to_string();
        sqlx::query!(
            "INSERT INTO fund (id, fund_identifier, name) VALUES ($1, '93', 'CPAM 93')",
            id,
        )
        .execute(pool)
        .await
        .expect("Failed to create test fund");
        id
    }

    #[tokio::test]
    async fn bas_041a_the_list_is_ordered_by_account_name_then_label() {
        let (repo, pool) = setup_test_repo().await;
        // The ids are in the reverse order of the names.
        for (id, name) in [
            ("a", "Zen"),
            ("b", "épargne"),
            ("c", "Divers"),
            ("d", "Epargne"),
        ] {
            sqlx::query("INSERT INTO bank_account (id, name) VALUES (?, ?)")
                .bind(id)
                .bind(name)
                .execute(&pool)
                .await
                .expect("seed");
        }
        for (account, label) in [
            ("a", "CHQ"),
            ("b", "VIR"),
            ("b", "élan"),
            ("b", "DIVERS"),
            ("b", "Vir"),
            ("c", "VIR"),
            ("d", "ELAN"),
        ] {
            sqlx::query("INSERT INTO bank_fund_label_mapping (id, bank_account_id, bank_label) VALUES (?, ?, ?)")
                .bind(format!("{account}-{label}"))
                .bind(account)
                .bind(label)
                .execute(&pool)
                .await
                .expect("seed");
        }

        let listed: Vec<String> = repo
            .find_all_mappings()
            .await
            .expect("the list")
            .into_iter()
            .map(|m| m.id)
            .collect();

        assert_eq!(
            listed,
            ["c-VIR", "b-DIVERS", "b-élan", "b-VIR", "b-Vir", "d-ELAN", "a-CHQ"]
        );
    }

    /// BAS-041D — a label whose fund is gone is left out of both reads, so the next
    /// import asks for it again; an ignored label (no fund) stays.
    #[tokio::test]
    async fn test_590_a_label_whose_fund_is_gone_is_left_out() {
        let (repo, pool) = setup_test_repo().await;
        let account = create_test_bank_account(&pool).await;
        let fund = create_test_fund(&pool).await;
        for (id, label, fund_id) in [
            ("l-live", "LIVE", Some(fund.as_str())),
            ("l-gone", "GONE", Some("gone-fund")),
            ("l-ignored", "IGNORED", None),
        ] {
            sqlx::query("INSERT INTO bank_fund_label_mapping (id, bank_account_id, bank_label, fund_id) VALUES (?, ?, ?, ?)")
                .bind(id)
                .bind(&account)
                .bind(label)
                .bind(fund_id)
                .execute(&pool)
                .await
                .expect("seed");
        }

        let mut for_account: Vec<String> = repo
            .find_mappings_for_account(&account)
            .await
            .unwrap()
            .into_iter()
            .map(|m| m.id)
            .collect();
        let mut all: Vec<String> = repo
            .find_all_mappings()
            .await
            .unwrap()
            .into_iter()
            .map(|m| m.id)
            .collect();

        for_account.sort();
        all.sort();
        assert_eq!(for_account, ["l-ignored", "l-live"]);
        assert_eq!(all, ["l-ignored", "l-live"]);
    }

    /// BAS-041D — a label whose fund is gone is reassigned and deleted by its id as any
    /// label.
    #[tokio::test]
    async fn test_590_a_label_whose_fund_is_gone_is_reassigned_and_deleted_by_id() {
        let (repo, pool) = setup_test_repo().await;
        let account = create_test_bank_account(&pool).await;
        let fund = create_test_fund(&pool).await;
        for id in ["l-reassigned", "l-deleted"] {
            sqlx::query("INSERT INTO bank_fund_label_mapping (id, bank_account_id, bank_label, fund_id) VALUES (?, ?, ?, 'gone-fund')")
                .bind(id)
                .bind(&account)
                .bind(id)
                .execute(&pool)
                .await
                .expect("seed");
        }

        let reassigned = repo
            .reassign_mapping("l-reassigned", Some(fund.clone()))
            .await
            .unwrap();
        let deleted = repo.delete_mapping("l-deleted").await.unwrap();

        assert!(deleted);
        assert_eq!(reassigned.map(|m| m.fund_id), Some(Some(fund)));
        let ids: Vec<String> = repo
            .find_all_mappings()
            .await
            .unwrap()
            .into_iter()
            .map(|m| m.id)
            .collect();
        assert_eq!(ids, ["l-reassigned"]);
    }

    #[tokio::test]
    async fn test_save_and_find_mapping() {
        let (repo, pool) = setup_test_repo().await;
        let account_id = create_test_bank_account(&pool).await;
        let fund_id = create_test_fund(&pool).await;

        let mapping = save(&pool, &account_id, "CPAM93", Some(&fund_id)).await;
        assert_eq!(mapping.bank_label, "CPAM93");
        assert_eq!(mapping.fund_id, Some(fund_id));

        let found = repo.find_mappings_for_account(&account_id).await.unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].bank_label, "CPAM93");
    }

    #[tokio::test]
    async fn test_update_existing_mapping() {
        let (repo, pool) = setup_test_repo().await;
        let account_id = create_test_bank_account(&pool).await;
        let fund_id = create_test_fund(&pool).await;

        let first = save(&pool, &account_id, "CPAM93", Some(&fund_id)).await;

        // Create a second fund
        let fund_id2 = Uuid::new_v4().to_string();
        sqlx::query!(
            "INSERT INTO fund (id, fund_identifier, name) VALUES ($1, '94', 'CPAM 94')",
            fund_id2,
        )
        .execute(&pool)
        .await
        .unwrap();

        // Save same label with different fund
        let updated = save(&pool, &account_id, "CPAM93", Some(&fund_id2)).await;

        assert_eq!(updated.id, first.id); // Same ID (updated)
        assert_eq!(updated.fund_id, Some(fund_id2));

        let found = repo.find_mappings_for_account(&account_id).await.unwrap();
        assert_eq!(found.len(), 1);
    }

    /// BAS-046 — no label is saved for an account deleted since the caller read it.
    #[tokio::test]
    async fn bas_046_no_label_is_saved_for_a_deleted_account() {
        let (_repo, pool) = setup_test_repo().await;
        let mut conn = pool.acquire().await.expect("a connection");

        let saved =
            SqliteBankFundLabelMappingRepository::save_in(&mut conn, "gone", "CPAM93", None).await;

        drop(conn);
        assert!(saved.is_err());
        let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM bank_fund_label_mapping")
            .fetch_one(&pool)
            .await
            .expect("count");
        assert_eq!(rows, 0);
    }

    #[tokio::test]
    async fn test_empty_account_returns_empty() {
        let (repo, _pool) = setup_test_repo().await;
        let found = repo.find_mappings_for_account("nonexistent").await.unwrap();
        assert!(found.is_empty());
    }

    /// R8: rejected labels are stored with fund_id = NULL (ADR-009)
    #[tokio::test]
    async fn test_save_rejected_mapping_stores_null_fund_id() {
        let (repo, pool) = setup_test_repo().await;
        let account_id = create_test_bank_account(&pool).await;

        let mapping = save(&pool, &account_id, "CHARGES", None).await;

        assert_eq!(mapping.bank_label, "CHARGES");
        assert_eq!(
            mapping.fund_id, None,
            "a rejected label is stored with no fund"
        );

        let found = repo.find_mappings_for_account(&account_id).await.unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].fund_id, None);
    }

    /// R9: re-saving a confirmed mapping (idempotent upsert) preserves the same UUID
    #[tokio::test]
    async fn test_save_label_mappings_idempotent() {
        let (repo, pool) = setup_test_repo().await;
        let account_id = create_test_bank_account(&pool).await;
        let fund_id = create_test_fund(&pool).await;

        let first = save(&pool, &account_id, "CPAM93", Some(&fund_id)).await;

        // Re-save the same label → same fund (idempotent)
        let second = save(&pool, &account_id, "CPAM93", Some(&fund_id)).await;

        assert_eq!(first.id, second.id, "Upsert must preserve UUID");

        let found = repo.find_mappings_for_account(&account_id).await.unwrap();
        assert_eq!(
            found.len(),
            1,
            "Only one row should exist after idempotent save"
        );
    }
}
