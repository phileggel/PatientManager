use std::sync::Arc;

use crate::{
    context::fund::{Fund, FundError, FundPaymentGroup, FundPaymentRepository, FundRepository},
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

    /// Identifier uniqueness among the funds in use, shared by the create and
    /// update paths (DEBT-039). `exempt_id` lets an edit keep its own
    /// identifier; `None` refuses any match. Checked before the write so the
    /// refusal keeps its code: the unique index would answer `anyhow`, which
    /// reads as a database failure.
    async fn ensure_identifier_unique(
        &self,
        identifier: &str,
        exempt_id: Option<&str>,
    ) -> Result<(), FundError> {
        let other = self.find_fund_by_identifier(identifier).await?;
        match other {
            Some(other) if exempt_id != Some(other.id.as_str()) => {
                Err(FundError::IdentifierAlreadyUsed)
            }
            _ => Ok(()),
        }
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

    pub async fn find_fund_by_identifier(
        &self,
        identifier: &str,
    ) -> Result<Option<Fund>, FundError> {
        self.repository
            .find_fund_by_identifier(identifier)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "find_fund_by_identifier: repository failed");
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
        self.ensure_identifier_unique(&fund.fund_identifier, Some(&fund.id))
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

    /// Create fund payment group with procedures
    pub async fn create_group(
        &self,
        fund_id: String,
        payment_date: String,
        total_amount: i64,
        procedure_ids: Vec<String>,
        is_silent: bool,
    ) -> Result<FundPaymentGroup, FundError> {
        tracing::info!(
            target: BACKEND,
            fund_id = %fund_id,
            payment_date = %payment_date,
            count = procedure_ids.len(),
            "Creating fund payment group"
        );

        let created_group = self
            .repository
            .create_group(fund_id, payment_date, total_amount, procedure_ids)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, error = %e, "Failed to create fund payment group");
                FundError::DatabaseError
            })?;

        if !is_silent {
            let _ = self
                .event_bus
                .publish::<crate::shared::event_bus::FundPaymentGroupUpdated>(
                    crate::shared::event_bus::FundPaymentGroupUpdated,
                );
        }

        Ok(created_group)
    }

    /// Check if a group with matching (fund_id, payment_date, total_amount) already exists
    pub async fn exists_group(
        &self,
        fund_id: &str,
        payment_date: &str,
        total_amount: i64,
    ) -> Result<bool, FundError> {
        self.repository
            .exists_group(fund_id, payment_date, total_amount)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, error = %e, "Failed to check fund payment group existence");
                FundError::DatabaseError
            })
    }

    /// Update fund payment group
    pub async fn update_group(
        &self,
        group_id: String,
        payment_date: String,
        procedure_ids: Vec<String>,
        total_amount: i64,
    ) -> Result<FundPaymentGroup, FundError> {
        tracing::info!(
            target: BACKEND,
            group_id = %group_id,
            payment_date = %payment_date,
            count = procedure_ids.len(),
            "Updating fund payment group"
        );

        // Update payment group
        let stored = self
            .repository
            .read_group(&group_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, error = %e, "Failed to read fund payment group");
                FundError::DatabaseError
            })?
            .ok_or_else(|| FundError::PaymentGroupNotFound {
                fund_payment_group_id: group_id.clone(),
            })?;

        // TODO-019 — the edit goes through the aggregate, which builds the new lines.
        let group = stored.edit(payment_date, procedure_ids, total_amount)?;
        let new_lines = group.lines.clone();

        let updated_group = self.repository.update_group(group).await.map_err(|e| {
            tracing::error!(target: BACKEND, error = %e, "Failed to update fund payment group");
            FundError::DatabaseError
        })?;

        // Delete old lines
        self.repository
            .delete_lines_by_group(&group_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, error = %e, "Failed to delete fund payment lines");
                FundError::DatabaseError
            })?;

        if !new_lines.is_empty() {
            self.repository.create_lines(new_lines).await.map_err(|e| {
                tracing::error!(target: BACKEND, error = %e, "Failed to create fund payment lines");
                FundError::DatabaseError
            })?;
        }

        let _ = self
            .event_bus
            .publish::<crate::shared::event_bus::FundPaymentGroupUpdated>(
                crate::shared::event_bus::FundPaymentGroupUpdated,
            );

        Ok(updated_group)
    }

    /// Delete fund payment lines by group ID
    pub async fn delete_lines_by_group(&self, group_id: &str) -> Result<(), FundError> {
        self.repository
            .delete_lines_by_group(group_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, error = %e, "Failed to delete fund payment lines");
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

    /// Delete fund payment group
    pub async fn delete_group(&self, group_id: String) -> Result<(), FundError> {
        tracing::info!(target: BACKEND, group_id = %group_id, "Deleting fund payment group");

        self.repository.delete_group(&group_id).await.map_err(|e| {
            tracing::error!(target: BACKEND, error = %e, "Failed to delete fund payment group");
            FundError::DatabaseError
        })?;

        let _ = self
            .event_bus
            .publish::<crate::shared::event_bus::FundPaymentGroupUpdated>(
                crate::shared::event_bus::FundPaymentGroupUpdated,
            );

        Ok(())
    }
}

#[cfg(test)]
#[path = "service_tests.rs"]
mod tests;
