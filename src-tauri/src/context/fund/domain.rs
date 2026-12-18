use std::collections::HashSet;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use specta::Type;
use uuid::Uuid;

use crate::context::fund::error::{FundError, FundInvalidReason, FundPaymentGroupInvalidReason};
use crate::shared::domain::iso_date::read_iso_date;

/// Fund aggregate root
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct Fund {
    pub fund_identifier: String,
    pub name: String,

    /// Temporary ID used during batch imports to map temp_id → real_id
    /// None for funds created through regular API
    /// Some(uuid) for funds created via Excel import
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temp_id: Option<String>,

    /// Metadata - not a domain property
    pub id: String,
}

impl Fund {
    /// Creates a new Fund with validation and generates ID. The identifier
    /// and the name are trimmed, as for an edit.
    pub fn new(fund_identifier: String, name: String) -> Result<Self, FundError> {
        let (fund_identifier, name) = Self::read_input(fund_identifier, name);
        Self::validate(&fund_identifier, &name)?;

        Ok(Self {
            id: Uuid::new_v4().to_string(),
            fund_identifier,
            name,
            temp_id: None,
        })
    }

    /// Creates a new Fund from batch import with temporary ID.
    pub fn new_with_temp_id(
        fund_identifier: String,
        name: String,
        temp_id: String,
    ) -> Result<Self, FundError> {
        Self::validate(&fund_identifier, &name)?;

        Ok(Self {
            id: Uuid::new_v4().to_string(),
            fund_identifier,
            name,
            temp_id: Some(temp_id),
        })
    }

    /// What this stored fund becomes when a user edits its identifier and its
    /// name: both trimmed and validated, everything else kept.
    pub fn edit(&self, fund_identifier: String, name: String) -> Result<Self, FundError> {
        let (fund_identifier, name) = Self::read_input(fund_identifier, name);
        Self::validate(&fund_identifier, &name)?;
        Ok(Self {
            fund_identifier,
            name,
            ..self.clone()
        })
    }

    /// Restores an Fund from database storage (no validation).
    /// Data from storage is already validated.
    pub fn restore(id: String, fund_identifier: String, name: String) -> Self {
        Self {
            id,
            fund_identifier,
            name,
            temp_id: None,
        }
    }

    /// What a form sent, as the domain reads it: both values trimmed.
    fn read_input(fund_identifier: String, name: String) -> (String, String) {
        (fund_identifier.trim().to_string(), name.trim().to_string())
    }

    /// Validates fund fields: every reason for a refusal, not the first one.
    fn validate(fund_identifier: &str, name: &str) -> Result<(), FundError> {
        let mut reasons = Vec::new();
        if fund_identifier.trim().is_empty() {
            reasons.push(FundInvalidReason::IdentifierEmpty);
        }
        if name.trim().is_empty() {
            reasons.push(FundInvalidReason::NameEmpty);
        }
        if reasons.is_empty() {
            Ok(())
        } else {
            Err(FundError::FundInvalid { reasons })
        }
    }
}

/// Status of a fund payment group in the bank reconciliation lifecycle
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FundPaymentGroupStatus {
    /// Group is active — not yet bank-reconciled, can be edited or deleted
    #[default]
    Active,
    /// Group has been bank-reconciled — locked, cannot be edited or deleted
    BankPaid,
}

/// Where a fund payment group comes from, set once at creation (REF-240).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum GroupOrigin {
    /// Money a fund paid: entered by hand, read from a fund or a bank statement
    #[default]
    Payment,
    /// The group a refund to a patient creates (REF-100); only the refund's
    /// cancellation (REF-210) removes it
    Refund,
}

/// FundPaymentGroup aggregate root
/// Represents a batch of payments from a single fund (e.g., CPAM payment run)
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct FundPaymentGroup {
    pub id: String,
    pub fund_id: String,
    #[serde(serialize_with = "serialize_date")]
    #[specta(type = String)]
    pub payment_date: NaiveDate,
    pub total_amount: i64,
    pub lines: Vec<FundPaymentLine>,
    pub status: FundPaymentGroupStatus,
    /// Derived from status: true when BankPaid. Group cannot be edited or deleted when locked.
    pub is_locked: bool,
    /// Set once at creation, never changed (REF-240).
    pub origin: GroupOrigin,
}

/// Serialize NaiveDate as ISO format string for serde
fn serialize_date<S>(date: &NaiveDate, serializer: S) -> std::result::Result<S::Ok, S::Error>
where
    S: serde::Serializer,
{
    serializer.serialize_str(&date.format("%Y-%m-%d").to_string())
}

/// What a fund payment form's reading learns from the stored data (FPM-120,
/// FPM-200).
#[derive(Debug, Clone, Copy, Default)]
pub struct FormReadings {
    /// The fund sent is not stored.
    pub fund_unknown: bool,
    /// A procedure the group cannot hold (FPM-120).
    pub procedures_refused: bool,
}

impl FundPaymentGroup {
    /// Creates a new FundPaymentGroup with validation and generates ID; it
    /// builds one line per procedure itself (DEBT-057). New groups start as
    /// Active (not yet bank-reconciled).
    pub fn new(
        fund_id: String,
        payment_date: String,
        total_amount: i64,
        procedure_ids: Vec<String>,
    ) -> Result<Self, FundError> {
        Self::with_id(
            Uuid::new_v4().to_string(),
            fund_id,
            payment_date,
            total_amount,
            procedure_ids,
        )
    }

    /// A new, Active FundPaymentGroup under a given id, with one line per
    /// procedure.
    pub fn with_id(
        id: String,
        fund_id: String,
        payment_date: String,
        total_amount: i64,
        procedure_ids: Vec<String>,
    ) -> Result<Self, FundError> {
        Self::validate(&fund_id, &payment_date, total_amount)?;
        let payment_date = Self::parse_payment_date(&payment_date)?;
        let lines = Self::lines_for(&id, &procedure_ids)?;

        Ok(Self {
            id,
            fund_id,
            payment_date,
            total_amount,
            lines,
            status: FundPaymentGroupStatus::Active,
            is_locked: false,
            origin: GroupOrigin::Payment,
        })
    }

    /// What this group becomes when a user edits it: a new payment date, a
    /// new total, one new line per procedure; the id, the fund and the status
    /// kept.
    pub fn edit(
        &self,
        payment_date: String,
        procedure_ids: Vec<String>,
        total_amount: i64,
    ) -> Result<Self, FundError> {
        Ok(Self {
            payment_date: Self::parse_payment_date(&payment_date)?,
            total_amount,
            lines: Self::lines_for(&self.id, &procedure_ids)?,
            ..self.clone()
        })
    }

    /// The group a refund to a patient creates (REF-100): settled at once
    /// (`BankPaid`, locked), its total the refunded amount taken back, its one
    /// line the refund procedure.
    pub fn refund(
        fund_id: String,
        payment_date: NaiveDate,
        amount: i64,
        procedure_id: String,
    ) -> Result<Self, FundError> {
        let id = Uuid::new_v4().to_string();
        let lines = Self::lines_for(&id, &[procedure_id])?;
        Ok(Self {
            id,
            fund_id,
            payment_date,
            total_amount: -amount,
            lines,
            status: FundPaymentGroupStatus::BankPaid,
            is_locked: true,
            origin: GroupOrigin::Refund,
        })
    }

    /// REF-240: a refund's group is removed only by cancelling the refund
    /// (REF-210), never deleted directly.
    pub fn ensure_deletable(&self) -> Result<(), FundError> {
        if self.origin == GroupOrigin::Refund {
            return Err(FundError::RefundGroupProtected);
        }
        Ok(())
    }

    /// Bank transfer matched: the group is settled and locked against edits
    /// and deletion. A group already settled or locked is not settled again
    /// (BSM-037): one group, one bank entry.
    pub fn confirm_bank_payment(&mut self) -> Result<(), FundError> {
        if self.is_locked || self.status == FundPaymentGroupStatus::BankPaid {
            return Err(FundError::BankPaymentAlreadyConfirmed {
                fund_payment_group_id: self.id.clone(),
            });
        }
        self.status = FundPaymentGroupStatus::BankPaid;
        self.is_locked = true;
        Ok(())
    }

    /// Bank transfer removed: the group is active again.
    pub fn revert_bank_payment(&mut self) {
        self.status = FundPaymentGroupStatus::Active;
        self.is_locked = false;
    }

    /// What a fund payment form sent, as the domain reads it (FPM-200,
    /// FPM-300A, FPM-120): the payment date parsed, or every refused field at
    /// once. The fund is judged only when the form sends one (`Some`): a
    /// creation. `read` is what only the stored funds and procedures tell.
    pub fn read_form(
        fund_id: Option<&str>,
        payment_date: &str,
        selected_count: usize,
        read: FormReadings,
    ) -> Result<NaiveDate, FundError> {
        let mut reasons = Vec::new();
        if fund_id.is_some_and(|id| id.trim().is_empty()) || read.fund_unknown {
            reasons.push(FundPaymentGroupInvalidReason::FundMissing);
        }
        let date = payment_date.trim();
        // FPM-200: the date every form reads alike.
        let parsed = read_iso_date(date);
        if date.is_empty() {
            reasons.push(FundPaymentGroupInvalidReason::DateMissing);
        } else if parsed.is_none() {
            reasons.push(FundPaymentGroupInvalidReason::DateInvalid);
        }
        if selected_count == 0 {
            reasons.push(FundPaymentGroupInvalidReason::NothingSelected);
        }
        if read.procedures_refused {
            reasons.push(FundPaymentGroupInvalidReason::ProcedureRefused);
        }
        match parsed {
            Some(date) if reasons.is_empty() => Ok(date),
            _ => Err(FundError::FundPaymentGroupInvalid { reasons }),
        }
    }

    /// FPM-300B — an edit to the same date and the same procedures, in any
    /// order, changes nothing.
    pub fn is_unchanged_by(&self, payment_date: NaiveDate, procedure_ids: &[String]) -> bool {
        let stored: HashSet<&str> = self.lines.iter().map(|l| l.procedure_id.as_str()).collect();
        let sent: HashSet<&str> = procedure_ids.iter().map(String::as_str).collect();
        self.payment_date == payment_date && stored == sent
    }

    /// The constructors' own guard while they take the date as text. Every caller
    /// passes a date already read (`read_form`, or a `NaiveDate` formatted), so it
    /// cannot fail from a form; taking a `NaiveDate` instead, with the error only
    /// this raises, is #845.
    fn parse_payment_date(payment_date: &str) -> Result<NaiveDate, FundError> {
        NaiveDate::parse_from_str(payment_date, "%Y-%m-%d")
            .map_err(|_| FundError::InvalidPaymentDateFormat)
    }

    fn lines_for(
        group_id: &str,
        procedure_ids: &[String],
    ) -> Result<Vec<FundPaymentLine>, FundError> {
        procedure_ids
            .iter()
            .map(|procedure_id| FundPaymentLine::new(group_id.to_string(), procedure_id.clone()))
            .collect()
    }

    /// Restores a FundPaymentGroup from database storage (no validation).
    /// Data from storage is already validated. is_locked is derived from status.
    pub fn restore(
        id: String,
        fund_id: String,
        payment_date: NaiveDate,
        total_amount: i64,
        lines: Vec<FundPaymentLine>,
        status: FundPaymentGroupStatus,
        origin: GroupOrigin,
    ) -> Self {
        let is_locked = status == FundPaymentGroupStatus::BankPaid;

        Self {
            id,
            fund_id,
            payment_date,
            total_amount,
            lines,
            status,
            is_locked,
            origin,
        }
    }

    /// Whether a total can be a fund-payment group's: it must be positive. The
    /// one statement of the rule — callers that must know before building a
    /// group (FPA-070, FPA-075) ask here.
    pub fn accepts_total(total_amount: i64) -> bool {
        total_amount > 0
    }

    /// Validates fund payment group fields.
    fn validate(fund_id: &str, _payment_date: &str, total_amount: i64) -> Result<(), FundError> {
        if fund_id.trim().is_empty() {
            return Err(FundError::FundIdEmpty);
        }
        if !Self::accepts_total(total_amount) {
            return Err(FundError::TotalAmountNotPositive);
        }
        Ok(())
    }
}

/// FundPaymentLine aggregate
/// Links a fund payment group to a specific procedure
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct FundPaymentLine {
    pub id: String,
    pub fund_payment_group_id: String,
    pub procedure_id: String,
}

impl FundPaymentLine {
    /// Creates a new FundPaymentLine with validation and generates ID.
    pub fn new(fund_payment_group_id: String, procedure_id: String) -> Result<Self, FundError> {
        Self::validate(&fund_payment_group_id, &procedure_id)?;

        Ok(Self {
            id: Uuid::new_v4().to_string(),
            fund_payment_group_id,
            procedure_id,
        })
    }

    /// Restores a FundPaymentLine from database storage (no validation).
    /// Data from storage is already validated.
    pub fn restore(id: String, fund_payment_group_id: String, procedure_id: String) -> Self {
        Self {
            id,
            fund_payment_group_id,
            procedure_id,
        }
    }

    /// Validates fund payment line fields.
    fn validate(fund_payment_group_id: &str, procedure_id: &str) -> Result<(), FundError> {
        if fund_payment_group_id.trim().is_empty() {
            return Err(FundError::FundPaymentGroupIdEmpty);
        }
        if procedure_id.trim().is_empty() {
            return Err(FundError::LineProcedureIdEmpty);
        }
        Ok(())
    }
}

/// FundPaymentRepository trait for fund payment group and line operations
#[cfg_attr(test, mockall::automock)]
#[async_trait::async_trait]
pub trait FundPaymentRepository: Send + Sync {
    /// Create a fund payment group with lines (atomic operation)
    /// Repository generates IDs and timestamps
    async fn create_group(
        &self,
        fund_id: String,
        payment_date: String,
        total_amount: i64,
        procedure_ids: Vec<String>,
    ) -> anyhow::Result<FundPaymentGroup>;
    async fn read_group(&self, id: &str) -> anyhow::Result<Option<FundPaymentGroup>>;
    /// The group holding this procedure's line, if any (REF-070).
    async fn find_group_id_by_procedure(
        &self,
        procedure_id: &str,
    ) -> anyhow::Result<Option<String>>;
    async fn read_all_groups(&self) -> anyhow::Result<Vec<FundPaymentGroup>>;
    async fn update_group_status(
        &self,
        group_id: &str,
        status: FundPaymentGroupStatus,
    ) -> anyhow::Result<()>;
    /// Check if a group with matching (fund_id, payment_date, total_amount) already exists
    async fn exists_group(
        &self,
        fund_id: &str,
        payment_date: &str,
        total_amount: i64,
    ) -> anyhow::Result<bool>;
}

#[cfg(test)]
#[path = "domain_tests.rs"]
mod tests;
