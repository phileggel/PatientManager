use anyhow::{anyhow, Context};
use sqlx::SqlitePool;
use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};

use super::{
    Fund, FundPaymentGroup, FundPaymentGroupStatus, FundPaymentLine, FundPaymentRepository,
    GroupOrigin,
};
use crate::shared::logger::BACKEND;

/// Internal row type for affiliated fund database mapping
#[derive(sqlx::FromRow)]
pub struct FundRow {
    pub id: String,
    pub fund_identifier: String,
    pub name: String,
}

// Conversion function from row type to domain object
impl From<FundRow> for Fund {
    fn from(row: FundRow) -> Self {
        Fund::restore(row.id, row.fund_identifier, row.name)
    }
}

/// AffiliatedFundRepository trait defines the contract for affiliated fund data access
///
/// Implementations of this trait handle persistence and retrieval of affiliated fund data.
/// The application layer uses this trait without knowing about concrete implementations (e.g., database).
#[cfg_attr(test, mockall::automock)]
#[async_trait::async_trait]
pub trait FundRepository: Send + Sync {
    async fn create_fund(&self, fund_identifier: &str, fund_name: &str) -> anyhow::Result<Fund>;
    async fn read_all_funds(&self) -> anyhow::Result<Vec<Fund>>;
    async fn read_fund(&self, id: &str) -> anyhow::Result<Option<Fund>>;
    async fn update_fund(&self, fund: Fund) -> anyhow::Result<Fund>;
    async fn find_fund_by_identifier(&self, identifier: &str) -> anyhow::Result<Option<Fund>>;
}

/// Alphabetical order a user expects: case and accents ignored ("Élan" sits with the E's).
/// SQLite's NOCASE folds ASCII only, so the sort happens here.
fn name_sort_key(name: &str) -> String {
    name.nfd()
        .filter(|c| !is_combining_mark(*c))
        .collect::<String>()
        .to_lowercase()
}

pub struct SqliteFundRepository {
    pool: SqlitePool,
}

impl SqliteFundRepository {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    /// Insert one fund on a connection the caller owns — the write behind
    /// `create_fund`, also used by a unit of work (ADR-003).
    pub async fn insert_in(conn: &mut sqlx::SqliteConnection, fund: &Fund) -> anyhow::Result<()> {
        tracing::trace!(target: BACKEND, fund_id = %fund.id, fund_identifier = %fund.fund_identifier, "Inserting affiliated fund into database");

        sqlx::query!(
            r#"
            INSERT INTO fund (id, fund_identifier, name)
            VALUES ($1, $2, $3)
            "#,
            fund.id,
            fund.fund_identifier,
            fund.name,
        )
        .execute(conn)
        .await
        .map_err(|e| {
            if is_unique_constraint_violation(&e, "fund_identifier") {
                anyhow!("Fund identifier already exists")
            } else {
                anyhow::Error::from(e)
            }
        })?;

        Ok(())
    }

    /// Whether the fund is stored, on a connection the caller owns (ADR-003).
    pub async fn exists_in(conn: &mut sqlx::SqliteConnection, id: &str) -> anyhow::Result<bool> {
        let found = sqlx::query_scalar!(
            r#"SELECT EXISTS (SELECT 1 FROM fund WHERE id = ?) AS "found!: bool""#,
            id,
        )
        .fetch_one(conn)
        .await
        .context("Failed to look the fund up")?;
        Ok(found)
    }

    /// Delete one fund on a connection the caller owns — the write of a unit of work
    /// (ADR-003, PRO-290). False when a procedure or a fund payment group still uses it
    /// (PRO-291, the foreign keys refuse), or no row matched.
    pub async fn delete_in(conn: &mut sqlx::SqliteConnection, id: &str) -> anyhow::Result<bool> {
        tracing::trace!(target: BACKEND, fund_id = %id, "Deleting affiliated fund from database");

        match sqlx::query!("DELETE FROM fund WHERE id = ?", id)
            .execute(conn)
            .await
        {
            Ok(result) => Ok(result.rows_affected() > 0),
            Err(sqlx::Error::Database(e)) if e.is_foreign_key_violation() => Ok(false),
            Err(e) => Err(e).with_context(|| format!("Failed to delete fund {id}")),
        }
    }
}

#[async_trait::async_trait]
impl FundRepository for SqliteFundRepository {
    async fn create_fund(&self, fund_identifier: &str, fund_name: &str) -> anyhow::Result<Fund> {
        // Domain layer creates and validates the fund
        let fund = Fund::new(fund_identifier.to_string(), fund_name.to_string())?;

        let mut conn = self
            .pool
            .acquire()
            .await
            .context("Failed to acquire a connection")?;
        Self::insert_in(&mut conn, &fund).await?;

        tracing::debug!(target: BACKEND, fund_id = %fund.id, "Affiliated fund inserted successfully");

        Ok(fund)
    }

    async fn read_all_funds(&self) -> anyhow::Result<Vec<Fund>> {
        tracing::trace!(target: BACKEND, "Fetching all affiliated funds from database");

        let rows = sqlx::query_as!(
            FundRow,
            r#"
            SELECT id, fund_identifier, name
            FROM fund
            "#,
        )
        .fetch_all(&self.pool)
        .await?;

        let mut funds: Vec<Fund> = rows.into_iter().map(Fund::from).collect();
        funds.sort_by_cached_key(|f| (name_sort_key(&f.name), f.fund_identifier.clone()));
        Ok(funds)
    }

    async fn read_fund(&self, id: &str) -> anyhow::Result<Option<Fund>> {
        tracing::trace!(target: BACKEND, fund_id = %id, "Fetching affiliated fund from database");

        let row = sqlx::query_as!(
            FundRow,
            r#"
            SELECT id, fund_identifier, name
            FROM fund
            WHERE id = $1
            "#,
            id,
        )
        .fetch_optional(&self.pool)
        .await?;

        Ok(row.map(Fund::from))
    }

    async fn update_fund(&self, fund: Fund) -> anyhow::Result<Fund> {
        tracing::trace!(target: BACKEND, fund_identifier = %fund.fund_identifier, "Updating affiliated fund in database");

        sqlx::query!(
            r#"
            UPDATE fund
            SET fund_identifier = $1, name = $2
            WHERE id = $3
            "#,
            fund.fund_identifier,
            fund.name,
            fund.id,
        )
        .execute(&self.pool)
        .await
        .with_context(|| "Failed to update affiliated fund")?;

        tracing::trace!(target: BACKEND, fund_identifier = %fund.fund_identifier, "Affiliated fund updated successfully");
        Ok(fund.clone())
    }

    async fn find_fund_by_identifier(&self, identifier: &str) -> anyhow::Result<Option<Fund>> {
        tracing::trace!(target: BACKEND, fund_identifier = %identifier, "Fetching affiliated fund by identifier from database");

        let row = sqlx::query_as!(
            FundRow,
            r#"
            SELECT id, fund_identifier, name
            FROM fund
            WHERE fund_identifier = $1
            "#,
            identifier,
        )
        .fetch_optional(&self.pool)
        .await?;

        Ok(row.map(Fund::from))
    }
}

/// Helper function to check if an error is a UNIQUE constraint violation
fn is_unique_constraint_violation(error: &sqlx::Error, column: &str) -> bool {
    if let sqlx::Error::Database(db_err) = error {
        let msg = db_err.message();
        msg.contains("UNIQUE constraint failed") && msg.contains(column)
    } else {
        false
    }
}

// ============ Fund Payment Repository ============

/// Database row types for fund payment operations
#[derive(sqlx::FromRow)]
pub struct FundPaymentGroupRow {
    pub id: String,
    pub fund_id: String,
    pub payment_date: chrono::NaiveDate,
    pub total_amount: i64,
    pub status: String,
    pub origin: String,
}

fn parse_group_origin(s: &str) -> GroupOrigin {
    match s {
        "REFUND" => GroupOrigin::Refund,
        _ => GroupOrigin::Payment,
    }
}

fn group_origin_to_str(o: GroupOrigin) -> &'static str {
    match o {
        GroupOrigin::Payment => "PAYMENT",
        GroupOrigin::Refund => "REFUND",
    }
}

fn parse_group_status(s: &str) -> FundPaymentGroupStatus {
    match s {
        "BANK_PAYED" => FundPaymentGroupStatus::BankPaid,
        _ => FundPaymentGroupStatus::Active,
    }
}

fn group_status_to_str(s: FundPaymentGroupStatus) -> &'static str {
    match s {
        FundPaymentGroupStatus::Active => "ACTIVE",
        FundPaymentGroupStatus::BankPaid => "BANK_PAYED",
    }
}

impl From<FundPaymentGroupRow> for FundPaymentGroup {
    fn from(row: FundPaymentGroupRow) -> Self {
        let status = parse_group_status(&row.status);
        FundPaymentGroup::restore(
            row.id,
            row.fund_id,
            row.payment_date,
            row.total_amount,
            Vec::new(), // Lines are fetched separately in repository
            status,
            parse_group_origin(&row.origin),
        )
    }
}

#[derive(sqlx::FromRow)]
pub struct FundPaymentLineRow {
    pub id: String,
    pub fund_payment_group_id: String,
    pub procedure_id: String,
}

impl From<FundPaymentLineRow> for FundPaymentLine {
    fn from(row: FundPaymentLineRow) -> Self {
        // Use restore (no validation, direct from database)
        FundPaymentLine::restore(row.id, row.fund_payment_group_id, row.procedure_id)
    }
}

pub struct SqliteFundPaymentRepository {
    pool: SqlitePool,
}

impl SqliteFundPaymentRepository {
    /// PRO-291 — how many fund payment groups use `fund_id`, on a connection the
    /// caller owns (ADR-003).
    pub async fn count_groups_of_fund_in(
        conn: &mut sqlx::SqliteConnection,
        fund_id: &str,
    ) -> anyhow::Result<usize> {
        let count = sqlx::query_scalar!(
            r#"SELECT COUNT(*) AS "count!: i64" FROM fund_payment_group WHERE fund_id = ?"#,
            fund_id,
        )
        .fetch_one(conn)
        .await
        .context("Failed to count the payment groups of a fund")?;
        usize::try_from(count).context("A payment group count out of range")
    }

    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

impl SqliteFundPaymentRepository {
    /// Insert one group and its lines on a connection the caller owns — the
    /// write of a unit of work (ADR-003).
    pub async fn insert_group_in(
        conn: &mut sqlx::SqliteConnection,
        group: &FundPaymentGroup,
    ) -> anyhow::Result<()> {
        let status_str = group_status_to_str(group.status);
        let origin_str = group_origin_to_str(group.origin);
        sqlx::query!(
            r#"
                INSERT INTO fund_payment_group (
                    id, fund_id, payment_date, total_amount, status, origin
                )
                VALUES ($1, $2, $3, $4, $5, $6)
                "#,
            group.id,
            group.fund_id,
            group.payment_date,
            group.total_amount,
            status_str,
            origin_str,
        )
        .execute(&mut *conn)
        .await
        .context("Failed to insert fund payment group")?;

        for line in &group.lines {
            sqlx::query!(
                r#"
                    INSERT INTO fund_payment_line (
                        id, fund_payment_group_id, procedure_id
                    )
                    VALUES ($1, $2, $3)
                    "#,
                line.id,
                line.fund_payment_group_id,
                line.procedure_id,
            )
            .execute(&mut *conn)
            .await
            .context("Failed to insert fund payment line")?;
        }

        Ok(())
    }

    /// Delete a group's lines on a connection the caller owns (ADR-003).
    pub(crate) async fn delete_lines_in(
        conn: &mut sqlx::SqliteConnection,
        group_id: &str,
    ) -> anyhow::Result<()> {
        tracing::trace!(target: BACKEND, group_id = %group_id, "Deleting fund payment lines");

        sqlx::query!(
            "DELETE FROM fund_payment_line WHERE fund_payment_group_id = ?",
            group_id
        )
        .execute(conn)
        .await
        .context("Failed to delete fund payment lines")?;

        Ok(())
    }

    /// Delete a group, its lines gone already, on a connection the caller owns
    /// (ADR-003).
    pub(crate) async fn delete_group_in(
        conn: &mut sqlx::SqliteConnection,
        group_id: &str,
    ) -> anyhow::Result<()> {
        tracing::trace!(target: BACKEND, group_id = %group_id, "Deleting fund payment group");

        sqlx::query!(r#"DELETE FROM fund_payment_group WHERE id = ?"#, group_id)
            .execute(conn)
            .await
            .with_context(|| format!("Failed to delete fund payment group {}", group_id))?;

        Ok(())
    }

    /// Set a group's status on a connection the caller owns — the write behind
    /// `update_group_status`, also used by a unit of work that spans
    /// aggregates (ADR-003).
    pub async fn update_group_status_in(
        conn: &mut sqlx::SqliteConnection,
        group_id: &str,
        status: FundPaymentGroupStatus,
    ) -> anyhow::Result<()> {
        let status_str = group_status_to_str(status);
        tracing::info!(target: BACKEND, group_id = %group_id, status = %status_str, "Updating fund payment group status");

        let written = sqlx::query!(
            r#"UPDATE fund_payment_group SET status = ? WHERE id = ?"#,
            status_str,
            group_id,
        )
        .execute(conn)
        .await
        .with_context(|| {
            format!(
                "Failed to update status for fund payment group {}",
                group_id
            )
        })?;

        crate::shared::uow::ensure_row_reached(&written, "fund payment group", group_id)
    }
}

#[async_trait::async_trait]
impl FundPaymentRepository for SqliteFundPaymentRepository {
    async fn create_group(
        &self,
        fund_id: String,
        payment_date: String,
        total_amount: i64,
        procedure_ids: Vec<String>,
    ) -> anyhow::Result<FundPaymentGroup> {
        let group = FundPaymentGroup::new(
            fund_id.clone(),
            payment_date.clone(),
            total_amount,
            procedure_ids,
        )?;

        tracing::info!(
            target: BACKEND,
            group_id = %group.id,
            fund_id = %fund_id,
            line_count = group.lines.len(),
            "Creating fund payment group with lines (atomic)"
        );

        // Start transaction for atomic group + lines persistence
        let mut tx = self
            .pool
            .begin()
            .await
            .context("Failed to begin transaction")?;

        // Insert group
        let origin_str = group_origin_to_str(group.origin);
        sqlx::query!(
            r#"
            INSERT INTO fund_payment_group (
                id, fund_id, payment_date, total_amount, status, origin
            )
            VALUES ($1, $2, $3, $4, 'ACTIVE', $5)
            "#,
            group.id,
            group.fund_id,
            group.payment_date,
            group.total_amount,
            origin_str,
        )
        .execute(&mut *tx)
        .await
        .context("Failed to insert fund payment group")?;

        // Insert lines
        for line in &group.lines {
            sqlx::query!(
                r#"
                INSERT INTO fund_payment_line (
                    id, fund_payment_group_id, procedure_id
                )
                VALUES ($1, $2, $3)
                "#,
                line.id,
                line.fund_payment_group_id,
                line.procedure_id,
            )
            .execute(&mut *tx)
            .await
            .context("Failed to insert fund payment line")?;
        }

        tx.commit().await.context("Failed to commit transaction")?;

        tracing::trace!(
            target: BACKEND,
            group_id = %group.id,
            line_count = group.lines.len(),
            "Fund payment group with lines created successfully"
        );

        Ok(group)
    }

    async fn create_lines(
        &self,
        lines: Vec<FundPaymentLine>,
    ) -> anyhow::Result<Vec<FundPaymentLine>> {
        let mut tx = self
            .pool
            .begin()
            .await
            .context("Failed to begin transaction")?;

        for line in &lines {
            sqlx::query!(
                r#"
                INSERT INTO fund_payment_line (
                    id, fund_payment_group_id, procedure_id
                )
                VALUES ($1, $2, $3)
                "#,
                line.id,
                line.fund_payment_group_id,
                line.procedure_id,
            )
            .execute(&mut *tx)
            .await
            .context("Failed to insert fund payment line")?;
        }

        tx.commit().await.context("Failed to commit transaction")?;

        Ok(lines)
    }

    async fn read_group(&self, id: &str) -> anyhow::Result<Option<FundPaymentGroup>> {
        tracing::trace!(target: BACKEND, group_id = %id, "Fetching fund payment group from database");

        let group_row = sqlx::query_as!(
            FundPaymentGroupRow,
            r#"
            SELECT id, fund_id, payment_date AS "payment_date: chrono::NaiveDate", total_amount, status, origin
            FROM fund_payment_group
            WHERE id = $1
            "#,
            id,
        )
        .fetch_optional(&self.pool)
        .await?;

        if let Some(row) = group_row {
            let lines = sqlx::query_as!(
                FundPaymentLineRow,
                r#"
                SELECT id, fund_payment_group_id, procedure_id
                FROM fund_payment_line
                WHERE fund_payment_group_id = $1
                "#,
                id,
            )
            .fetch_all(&self.pool)
            .await?;

            let mut group = FundPaymentGroup::from(row);
            group.lines = lines.into_iter().map(FundPaymentLine::from).collect();

            Ok(Some(group))
        } else {
            Ok(None)
        }
    }

    async fn find_group_id_by_procedure(
        &self,
        procedure_id: &str,
    ) -> anyhow::Result<Option<String>> {
        let group_id = sqlx::query_scalar!(
            r#"
            SELECT l.fund_payment_group_id
            FROM fund_payment_line l
            JOIN fund_payment_group g ON g.id = l.fund_payment_group_id
            WHERE l.procedure_id = $1
            "#,
            procedure_id,
        )
        .fetch_optional(&self.pool)
        .await?;
        Ok(group_id)
    }

    async fn read_all_groups(&self) -> anyhow::Result<Vec<FundPaymentGroup>> {
        tracing::trace!(target: BACKEND, "Fetching all fund payment groups from database");

        let group_rows = sqlx::query_as!(
            FundPaymentGroupRow,
            r#"
            SELECT id, fund_id, payment_date AS "payment_date: chrono::NaiveDate", total_amount, status, origin
            FROM fund_payment_group
            "#,
        )
        .fetch_all(&self.pool)
        .await?;

        let mut groups = Vec::new();

        for row in group_rows {
            let lines = sqlx::query_as!(
                FundPaymentLineRow,
                r#"
                SELECT id, fund_payment_group_id, procedure_id
                FROM fund_payment_line
                WHERE fund_payment_group_id = $1
                "#,
                row.id,
            )
            .fetch_all(&self.pool)
            .await?;

            let mut group = FundPaymentGroup::from(row);
            group.lines = lines.into_iter().map(FundPaymentLine::from).collect();

            groups.push(group);
        }

        Ok(groups)
    }

    async fn update_group(&self, group: FundPaymentGroup) -> anyhow::Result<FundPaymentGroup> {
        tracing::trace!(target: BACKEND, group_id = %group.id, "Updating fund payment group in database");

        let payment_date_str = group.payment_date.format("%Y-%m-%d").to_string();

        sqlx::query!(
            r#"
            UPDATE fund_payment_group
            SET payment_date = $1, total_amount = $2
            WHERE id = $3
            "#,
            payment_date_str,
            group.total_amount,
            group.id,
        )
        .execute(&self.pool)
        .await
        .with_context(|| "Failed to update fund payment group")?;

        tracing::trace!(target: BACKEND, group_id = %group.id, "Fund payment group updated successfully");
        Ok(group)
    }

    async fn update_group_status(
        &self,
        group_id: &str,
        status: FundPaymentGroupStatus,
    ) -> anyhow::Result<()> {
        let mut conn = self.pool.acquire().await?;
        Self::update_group_status_in(&mut conn, group_id, status).await
    }

    async fn delete_lines_by_group(&self, group_id: &str) -> anyhow::Result<()> {
        Self::delete_lines_in(&mut *self.pool.acquire().await?, group_id).await
    }

    async fn delete_group(&self, group_id: &str) -> anyhow::Result<()> {
        Self::delete_group_in(&mut *self.pool.acquire().await?, group_id).await
    }

    async fn exists_group(
        &self,
        fund_id: &str,
        payment_date: &str,
        total_amount: i64,
    ) -> anyhow::Result<bool> {
        let count = sqlx::query_scalar!(
            r#"
            SELECT COUNT(*) as "count: i32"
            FROM fund_payment_group
            WHERE fund_id = $1 AND payment_date = $2 AND total_amount = $3
            "#,
            fund_id,
            payment_date,
            total_amount,
        )
        .fetch_one(&self.pool)
        .await?;

        Ok(count > 0)
    }
}

#[cfg(test)]
#[path = "repository_tests.rs"]
mod tests;
