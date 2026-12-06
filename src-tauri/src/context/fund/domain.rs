use std::collections::HashSet;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use specta::Type;
use uuid::Uuid;

use crate::context::fund::error::{FundError, FundInvalidReason, FundPaymentGroupInvalidReason};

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

    /// Creates an Fund with an existing ID and validation.
    /// Does NOT generate a new ID.
    pub fn with_id(id: String, fund_identifier: String, name: String) -> Result<Self, FundError> {
        Self::validate(&fund_identifier, &name)?;

        Ok(Self {
            id,
            fund_identifier,
            name,
            temp_id: None,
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
    /// FPM-300A): the payment date parsed, or every refused field at once.
    /// The fund is judged only when the form sends one (`Some`): a creation.
    pub fn read_form(
        fund_id: Option<&str>,
        payment_date: &str,
        selected_count: usize,
    ) -> Result<NaiveDate, FundError> {
        let mut reasons = Vec::new();
        if fund_id.is_some_and(|id| id.trim().is_empty()) {
            reasons.push(FundPaymentGroupInvalidReason::FundMissing);
        }
        let date = payment_date.trim();
        // FPM-200 — four-digit year, then a month and a day of one or two digits
        // (the bank entry forms read theirs alike, BSM-020): chrono alone would
        // also take a short year, a sign or inner spaces.
        let shaped = matches!(
            date.split('-').map(str::len).collect::<Vec<_>>().as_slice(),
            [4, 1..=2, 1..=2]
        );
        let parsed = (shaped && date.chars().all(|c| c.is_ascii_digit() || c == '-'))
            .then(|| NaiveDate::parse_from_str(date, "%Y-%m-%d").ok())
            .flatten();
        if date.is_empty() {
            reasons.push(FundPaymentGroupInvalidReason::DateMissing);
        } else if parsed.is_none() {
            reasons.push(FundPaymentGroupInvalidReason::DateInvalid);
        }
        if selected_count == 0 {
            reasons.push(FundPaymentGroupInvalidReason::NothingSelected);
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

    /// Creates a FundPaymentLine with an existing ID and validation.
    /// Does NOT generate a new ID.
    pub fn with_id(
        id: String,
        fund_payment_group_id: String,
        procedure_id: String,
    ) -> Result<Self, FundError> {
        Self::validate(&fund_payment_group_id, &procedure_id)?;

        Ok(Self {
            id,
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

    async fn create_lines(
        &self,
        lines: Vec<FundPaymentLine>,
    ) -> anyhow::Result<Vec<FundPaymentLine>>;
    async fn read_group(&self, id: &str) -> anyhow::Result<Option<FundPaymentGroup>>;
    async fn read_lines_by_group(&self, group_id: &str) -> anyhow::Result<Vec<FundPaymentLine>>;
    /// The group holding this procedure's line, if any (REF-070).
    async fn find_group_id_by_procedure(
        &self,
        procedure_id: &str,
    ) -> anyhow::Result<Option<String>>;
    async fn read_all_groups(&self) -> anyhow::Result<Vec<FundPaymentGroup>>;
    async fn update_group(&self, group: FundPaymentGroup) -> anyhow::Result<FundPaymentGroup>;
    async fn update_group_status(
        &self,
        group_id: &str,
        status: FundPaymentGroupStatus,
    ) -> anyhow::Result<()>;
    async fn delete_lines_by_group(&self, group_id: &str) -> anyhow::Result<()>;
    async fn delete_group(&self, group_id: &str) -> anyhow::Result<()>;
    /// Check if a group with matching (fund_id, payment_date, total_amount) already exists
    async fn exists_group(
        &self,
        fund_id: &str,
        payment_date: &str,
        total_amount: i64,
    ) -> anyhow::Result<bool>;

    /// Persist a fully-constructed FundPaymentGroup with its lines, preserving status/is_locked.
    /// Used for overpayment refund groups created with BankPaid status + negative amount (REF-100).
    async fn persist_group(&self, group: FundPaymentGroup) -> anyhow::Result<FundPaymentGroup>;
}

#[cfg(test)]
mod tests {
    use super::*;

    // --- Fund ---

    fn reasons(result: Result<Fund, FundError>) -> Vec<FundInvalidReason> {
        match result {
            Err(FundError::FundInvalid { reasons }) => reasons,
            other => panic!("expected FundInvalid, got {other:?}"),
        }
    }

    #[test]
    fn a_fund_is_refused_for_every_empty_field_at_once() {
        let result = Fund::new("  ".to_string(), "".to_string());
        assert_eq!(
            reasons(result),
            vec![
                FundInvalidReason::IdentifierEmpty,
                FundInvalidReason::NameEmpty
            ]
        );
    }

    #[test]
    fn a_fund_is_refused_for_its_empty_name_only() {
        let result = Fund::new("75".to_string(), " ".to_string());
        assert_eq!(reasons(result), vec![FundInvalidReason::NameEmpty]);
    }

    #[test]
    fn a_new_fund_has_its_identifier_and_its_name_trimmed() {
        let fund = Fund::new(" 75 ".to_string(), "  CPAM 75 ".to_string())
            .expect("padded values are valid input");
        assert_eq!(fund.fund_identifier, "75");
        assert_eq!(fund.name, "CPAM 75");
    }

    #[test]
    fn an_edit_trims_and_keeps_the_id() {
        let stored = Fund::restore("f1".to_string(), "75".to_string(), "CPAM 75".to_string());
        let edited = stored
            .edit(" 59 ".to_string(), " CPAM 59".to_string())
            .expect("padded values are valid input");
        assert_eq!(edited.id, "f1");
        assert_eq!(edited.fund_identifier, "59");
        assert_eq!(edited.name, "CPAM 59");
    }

    #[test]
    fn an_edit_is_refused_for_an_empty_identifier() {
        let stored = Fund::restore("f1".to_string(), "75".to_string(), "CPAM 75".to_string());
        let result = stored.edit("".to_string(), "CPAM 75".to_string());
        assert_eq!(reasons(result), vec![FundInvalidReason::IdentifierEmpty]);
    }

    #[test]
    fn fund_new_rejects_empty_identifier() {
        assert!(Fund::new("".to_string(), "Name".to_string()).is_err());
    }

    #[test]
    fn fund_new_rejects_empty_name() {
        assert!(Fund::new("ID".to_string(), "".to_string()).is_err());
    }

    #[test]
    fn fund_with_id_rejects_empty_identifier() {
        assert!(Fund::with_id("my-id".to_string(), "".to_string(), "CPAM 75".to_string()).is_err());
    }

    #[test]
    fn fund_with_id_rejects_empty_name() {
        assert!(Fund::with_id("my-id".to_string(), "75".to_string(), "".to_string()).is_err());
    }

    // --- FundPaymentGroup ---

    #[test]
    fn fund_payment_group_new_success() {
        let g = FundPaymentGroup::new(
            "fund-1".to_string(),
            "2026-01-15".to_string(),
            10000,
            vec![],
        )
        .unwrap();
        assert!(!g.id.is_empty());
        assert_eq!(g.status, FundPaymentGroupStatus::Active);
        assert!(!g.is_locked);
    }

    #[test]
    fn fund_payment_group_new_rejects_empty_fund_id() {
        assert!(
            FundPaymentGroup::new("".to_string(), "2026-01-15".to_string(), 10000, vec![]).is_err()
        );
    }

    #[test]
    fn fund_payment_group_new_rejects_zero_amount() {
        assert!(
            FundPaymentGroup::new("fund-1".to_string(), "2026-01-15".to_string(), 0, vec![])
                .is_err()
        );
    }

    #[test]
    fn fund_payment_group_new_rejects_negative_amount() {
        assert!(FundPaymentGroup::new(
            "fund-1".to_string(),
            "2026-01-15".to_string(),
            -100,
            vec![]
        )
        .is_err());
    }

    #[test]
    fn fund_payment_group_restore_bank_paid_is_locked() {
        let g = FundPaymentGroup::restore(
            "id".to_string(),
            "fund-1".to_string(),
            NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
            10000,
            vec![],
            FundPaymentGroupStatus::BankPaid,
            GroupOrigin::Payment,
        );
        assert!(g.is_locked);
        assert_eq!(g.status, FundPaymentGroupStatus::BankPaid);
    }

    #[test]
    fn fund_payment_group_restore_active_not_locked() {
        let g = FundPaymentGroup::restore(
            "id".to_string(),
            "fund-1".to_string(),
            NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
            10000,
            vec![],
            FundPaymentGroupStatus::Active,
            GroupOrigin::Payment,
        );
        assert!(!g.is_locked);
    }

    #[test]
    fn debt_057_a_new_group_builds_one_line_per_procedure() {
        let g = FundPaymentGroup::new(
            "fund-1".to_string(),
            "2026-01-15".to_string(),
            10000,
            vec!["p1".to_string(), "p2".to_string()],
        )
        .unwrap();

        let procedures: Vec<&str> = g.lines.iter().map(|l| l.procedure_id.as_str()).collect();
        assert_eq!(procedures, vec!["p1", "p2"]);
        assert!(g.lines.iter().all(|l| l.fund_payment_group_id == g.id));
    }

    fn active_group() -> FundPaymentGroup {
        FundPaymentGroup::new(
            "fund-1".to_string(),
            "2026-01-15".to_string(),
            10000,
            vec!["p1".to_string()],
        )
        .unwrap()
    }

    #[test]
    fn todo_019_an_edit_changes_date_total_and_lines_and_keeps_the_rest() {
        let g = active_group();

        let edited = g
            .edit("2026-02-01".to_string(), vec!["p2".to_string()], 20000)
            .unwrap();

        assert_eq!(edited.id, g.id);
        assert_eq!(edited.fund_id, g.fund_id);
        assert_eq!(edited.status, g.status);
        assert_eq!(
            edited.payment_date,
            NaiveDate::from_ymd_opt(2026, 2, 1).unwrap()
        );
        assert_eq!(edited.total_amount, 20000);
        assert_eq!(edited.lines.len(), 1);
        assert_eq!(edited.lines[0].procedure_id, "p2");
        assert_eq!(edited.lines[0].fund_payment_group_id, g.id);
    }

    #[test]
    fn todo_019_an_edit_refuses_a_malformed_date() {
        let result = active_group().edit("15/01/2026".to_string(), vec![], 10000);

        assert!(matches!(result, Err(FundError::InvalidPaymentDateFormat)));
    }

    #[test]
    fn todo_019_confirm_bank_payment_settles_and_locks_the_group() {
        let mut g = active_group();

        g.confirm_bank_payment().expect("an active group");

        assert_eq!(g.status, FundPaymentGroupStatus::BankPaid);
        assert!(g.is_locked);
    }

    #[test]
    fn test_640_bsm_037_confirm_bank_payment_refuses_a_settled_or_locked_group() {
        let mut settled = active_group();
        settled.confirm_bank_payment().expect("an active group");
        let mut locked = active_group();
        locked.is_locked = true;

        for group in [&mut settled, &mut locked] {
            let id = group.id.clone();
            assert!(matches!(
                group.confirm_bank_payment(),
                Err(FundError::BankPaymentAlreadyConfirmed { fund_payment_group_id }) if fund_payment_group_id == id
            ));
        }
    }

    #[test]
    fn todo_019_revert_bank_payment_makes_the_group_active_again() {
        let mut g = active_group();
        g.confirm_bank_payment().expect("an active group");

        g.revert_bank_payment();

        assert_eq!(g.status, FundPaymentGroupStatus::Active);
        assert!(!g.is_locked);
    }

    // --- FundPaymentLine ---

    #[test]
    fn fund_payment_line_new_success() {
        let l = FundPaymentLine::new("group-1".to_string(), "proc-1".to_string()).unwrap();
        assert!(!l.id.is_empty());
        assert_eq!(l.fund_payment_group_id, "group-1");
        assert_eq!(l.procedure_id, "proc-1");
    }

    #[test]
    fn fund_payment_line_new_rejects_empty_group_id() {
        assert!(FundPaymentLine::new("".to_string(), "proc-1".to_string()).is_err());
    }

    #[test]
    fn fund_payment_line_new_rejects_empty_procedure_id() {
        assert!(FundPaymentLine::new("group-1".to_string(), "".to_string()).is_err());
    }

    #[test]
    fn fund_payment_line_with_id_rejects_empty_group_id() {
        assert!(
            FundPaymentLine::with_id("my-id".to_string(), "".to_string(), "p1".to_string())
                .is_err()
        );
    }

    #[test]
    fn fund_payment_line_with_id_rejects_empty_procedure_id() {
        assert!(
            FundPaymentLine::with_id("my-id".to_string(), "g1".to_string(), "".to_string())
                .is_err()
        );
    }

    // --- FundPaymentGroup::refund (DEBT-057, REF-100) ---

    fn refund_date() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 10, 17).expect("a valid date")
    }

    #[test]
    fn debt_057_a_refund_group_is_settled_with_its_negative_total_and_one_line() {
        let group =
            FundPaymentGroup::refund("f1".to_string(), refund_date(), 56_000, "p1".to_string())
                .expect("a positive refunded amount is valid");
        assert_eq!(group.total_amount, -56_000);
        assert_eq!(group.status, FundPaymentGroupStatus::BankPaid);
        assert!(group.is_locked);
        assert_eq!(group.fund_id, "f1");
        assert_eq!(group.payment_date, refund_date());
        assert_eq!(group.lines.len(), 1);
        assert_eq!(group.lines[0].procedure_id, "p1");
        assert_eq!(group.lines[0].fund_payment_group_id, group.id);
    }

    #[test]
    fn ref_240_a_refund_group_is_not_deletable() {
        let group =
            FundPaymentGroup::refund("f1".to_string(), refund_date(), 56_000, "p1".to_string())
                .expect("a positive refunded amount is valid");
        assert_eq!(group.origin, GroupOrigin::Refund);
        assert!(matches!(
            group.ensure_deletable(),
            Err(FundError::RefundGroupProtected)
        ));
    }

    #[test]
    fn ref_240_a_payment_group_is_deletable() {
        let group = FundPaymentGroup::new(
            "f1".to_string(),
            "2026-10-17".to_string(),
            56_000,
            vec!["p1".to_string()],
        )
        .expect("a valid group");
        assert_eq!(group.origin, GroupOrigin::Payment);
        assert!(group.ensure_deletable().is_ok());
    }

    #[test]
    fn debt_057_a_refund_needs_its_procedure() {
        let result =
            FundPaymentGroup::refund("f1".to_string(), refund_date(), 56_000, "".to_string());
        assert!(
            matches!(result, Err(FundError::LineProcedureIdEmpty)),
            "{result:?}"
        );
    }

    // --- FundPaymentGroup::read_form (FPM-200, FPM-300A) ---

    fn form_reasons(result: Result<NaiveDate, FundError>) -> Vec<FundPaymentGroupInvalidReason> {
        match result {
            Err(FundError::FundPaymentGroupInvalid { reasons }) => reasons,
            other => panic!("expected FundPaymentGroupInvalid, got {other:?}"),
        }
    }

    #[test]
    fn fpm_200_read_form_gives_every_refused_field_at_once() {
        assert_eq!(
            form_reasons(FundPaymentGroup::read_form(Some(" "), "", 0)),
            vec![
                FundPaymentGroupInvalidReason::FundMissing,
                FundPaymentGroupInvalidReason::DateMissing,
                FundPaymentGroupInvalidReason::NothingSelected,
            ]
        );
    }

    #[test]
    fn fpm_200_read_form_refuses_a_date_that_does_not_exist_or_is_misshapen() {
        for date in [
            "2026-02-31",
            "26-01-15",
            "2026-01-15x",
            "2026 -1-15",
            "15/01/2026",
        ] {
            assert_eq!(
                form_reasons(FundPaymentGroup::read_form(Some("fund-1"), date, 1)),
                vec![FundPaymentGroupInvalidReason::DateInvalid],
                "{date}"
            );
        }
    }

    #[test]
    fn fpm_200_read_form_accepts_a_one_digit_month_and_day() {
        let expected = NaiveDate::from_ymd_opt(2026, 3, 5).expect("a real date");
        assert!(matches!(
            FundPaymentGroup::read_form(Some("fund-1"), " 2026-3-5 ", 1),
            Ok(date) if date == expected
        ));
    }

    #[test]
    fn fpm_300a_read_form_does_not_judge_an_edit_s_fund() {
        assert_eq!(
            form_reasons(FundPaymentGroup::read_form(None, "2026-01-15", 0)),
            vec![FundPaymentGroupInvalidReason::NothingSelected]
        );
        assert!(FundPaymentGroup::read_form(None, "2026-01-15", 2).is_ok());
    }

    #[test]
    fn fpm_300b_an_edit_to_the_same_date_and_procedures_in_any_order_changes_nothing() {
        let ids = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let g = FundPaymentGroup::new(
            "fund-1".to_string(),
            "2026-01-15".to_string(),
            10000,
            ids(&["p1", "p2"]),
        )
        .unwrap();
        let date = NaiveDate::from_ymd_opt(2026, 1, 15).unwrap();
        assert!(g.is_unchanged_by(date, &ids(&["p2", "p1"])));
        assert!(!g.is_unchanged_by(date, &ids(&["p1"])));
        assert!(!g.is_unchanged_by(date.succ_opt().unwrap(), &ids(&["p1", "p2"])));
    }
}
