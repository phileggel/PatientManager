use std::collections::HashMap;
use std::sync::Arc;

use crate::{
    context::fund::{
        is_same_identifier, same_funds, Fund, FundError, FundPaymentGroup, FundPaymentRepository,
        FundRepository,
    },
    shared::{
        event_bus::{EventBus, FundPaymentGroupUpdated, FundUpdated},
        logger::BACKEND,
    },
};

/// Application service for affiliated fund operations
///
/// Handles business logic and coordinates between API and repository layers.
/// Depends on FundRepository trait, not concrete implementations.
pub struct FundService {
    repository: Arc<dyn FundRepository>,
    event_bus: Arc<EventBus>,
}

impl FundService {
    pub fn new(repository: Arc<dyn FundRepository>, event_bus: Arc<EventBus>) -> Self {
        FundService {
            repository,
            event_bus,
        }
    }

    /// Refuse an identifier that names another recorded fund (PRO-292A, PRO-292B).
    /// `edited` is the fund an edit is of, as stored: recorded twice already, it may
    /// change its case or its accents, never take the other's very spelling
    /// (PRO-292C). Checked before the write so the refusal keeps its code: the unique
    /// index would answer `anyhow`, which reads as a database failure.
    async fn ensure_identifier_unique(
        &self,
        identifier: &str,
        edited: Option<&Fund>,
    ) -> Result<(), FundError> {
        let funds = self.read_all_funds().await?;
        let keeps_its_words =
            edited.is_some_and(|fund| is_same_identifier(&fund.fund_identifier, identifier));
        let is_taken = same_funds(&funds, identifier)
            .into_iter()
            .filter(|other| edited.is_none_or(|fund| fund.id != other.id))
            .any(|other| !keeps_its_words || other.fund_identifier == identifier);
        if is_taken {
            return Err(FundError::IdentifierAlreadyUsed);
        }
        Ok(())
    }

    pub async fn create_fund(
        &self,
        fund_identifier: String,
        name: String,
    ) -> Result<Fund, FundError> {
        // Validated here so that a refusal keeps its code: the repository's own
        // construction answers `anyhow`, which reads as a database failure.
        let fund = Fund::new(fund_identifier, name)?;
        self.ensure_identifier_unique(&fund.fund_identifier, None)
            .await?;
        let result = self
            .repository
            .create_fund(&fund.fund_identifier, &fund.name)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "create_fund: repository failed");
                FundError::DatabaseError
            })?;
        let _ = self.event_bus.publish::<FundUpdated>(FundUpdated);
        Ok(result)
    }

    /// Tell listeners funds changed, after a unit of work that wrote them
    /// committed (ADR-003).
    pub fn notify_funds_updated(&self) {
        let _ = self.event_bus.publish::<FundUpdated>(FundUpdated);
    }

    pub async fn read_fund(&self, id: &str) -> Result<Option<Fund>, FundError> {
        self.repository.read_fund(id).await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "read_fund: repository failed");
            FundError::DatabaseError
        })
    }

    pub async fn read_all_funds(&self) -> Result<Vec<Fund>, FundError> {
        self.repository.read_all_funds().await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "read_all_funds: repository failed");
            FundError::DatabaseError
        })
    }

    /// A user's edit of a fund: its identifier and its name go through the
    /// aggregate (`Fund::edit`) onto the stored fund.
    pub async fn update_fund(&self, fund: Fund) -> Result<Fund, FundError> {
        let stored = self.read_fund(&fund.id).await?.ok_or_else(|| {
            tracing::warn!(target: BACKEND, fund_id = %fund.id, "update_fund: no such fund");
            FundError::FundNotFound
        })?;
        let fund = stored.edit(fund.fund_identifier, fund.name)?;
        self.ensure_identifier_unique(&fund.fund_identifier, Some(&stored))
            .await?;
        let result = self.repository.update_fund(fund).await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "update_fund: repository failed");
            FundError::DatabaseError
        })?;
        let _ = self.event_bus.publish::<FundUpdated>(FundUpdated);
        Ok(result)
    }
}

// ============ Fund Payment Service ============

/// Application service for fund payment operations (basic CRUD only)
///
/// Handles basic state management of FundPaymentGroup entities without cross-context logic.
/// Cross-context concerns (procedure updates) are handled by orchestration layer in use_cases.
/// Publishes FundUpdated events on state changes (fund payment is part of fund context).
pub struct FundPaymentService {
    repository: Arc<dyn FundPaymentRepository>,
    event_bus: Arc<EventBus>,
}

impl FundPaymentService {
    pub fn new(repository: Arc<dyn FundPaymentRepository>, event_bus: Arc<EventBus>) -> Self {
        Self {
            repository,
            event_bus,
        }
    }

    /// Read a fund payment group by ID
    pub async fn read_group(&self, id: &str) -> Result<Option<FundPaymentGroup>, FundError> {
        self.repository.read_group(id).await.map_err(|e| {
            tracing::error!(target: BACKEND, error = %e, "Failed to read fund payment group");
            FundError::DatabaseError
        })
    }

    /// The groups of these ids, read at once; an unknown id gives none.
    pub async fn read_groups(
        &self,
        ids: &[String],
    ) -> Result<HashMap<String, FundPaymentGroup>, FundError> {
        let groups = self.repository.read_groups(ids).await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "read_groups: repository failed");
            FundError::DatabaseError
        })?;
        Ok(groups.into_iter().map(|g| (g.id.clone(), g)).collect())
    }

    /// The group holding this procedure's line, if any (REF-070).
    pub async fn find_group_id_by_procedure(
        &self,
        procedure_id: &str,
    ) -> Result<Option<String>, FundError> {
        self.repository
            .find_group_id_by_procedure(procedure_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, error = %e, "Failed to find the group of a procedure");
                FundError::DatabaseError
            })
    }

    /// Read all fund payment groups
    pub async fn read_all_groups(&self) -> Result<Vec<FundPaymentGroup>, FundError> {
        self.repository.read_all_groups().await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "read_all_groups: repository failed");
            FundError::DatabaseError
        })
    }

    /// The ids of the groups with this fund, payment date and total, in a stable order
    pub async fn find_equal_group_ids(
        &self,
        fund_id: &str,
        payment_date: &str,
        total_amount: i64,
    ) -> Result<Vec<String>, FundError> {
        self.repository
            .find_equal_group_ids(fund_id, payment_date, total_amount)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, error = %e, "Failed to find equal fund payment groups");
                FundError::DatabaseError
            })
    }

    /// Tell listeners a group changed, after a unit of work that wrote it
    /// committed (ADR-003). The bank flows set a group's status that way.
    pub fn notify_group_updated(&self) {
        let _ = self
            .event_bus
            .publish::<FundPaymentGroupUpdated>(FundPaymentGroupUpdated);
    }
}

#[cfg(test)]
#[path = "service_tests.rs"]
mod tests;
