use crate::shared::domain::reserved_procedure_type::RESERVED_PROCEDURE_TYPE_ID;
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use specta::Type;
use uuid::Uuid;

use crate::context::patient::error::PatientError;

/// What a patient's defaults keep of their latest procedure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LatestProcedure {
    pub date: NaiveDate,
    pub procedure_type_id: String,
    pub fund_id: Option<String>,
    pub amount: i64,
}

/// The first given of the most recent.
fn most_recent<'a>(
    procedures: impl Iterator<Item = &'a LatestProcedure>,
) -> Option<&'a LatestProcedure> {
    procedures.reduce(|latest, other| {
        if other.date > latest.date {
            other
        } else {
            latest
        }
    })
}

impl LatestProcedure {
    /// PRO-261 — a refund or a negative line of a statement is never the latest.
    fn is_followed(&self) -> bool {
        self.amount >= 0
    }

    /// PRO-263 — whether its type is proposed for the next procedure.
    fn has_proposed_type(&self) -> bool {
        self.procedure_type_id != RESERVED_PROCEDURE_TYPE_ID
    }

    pub fn new(
        date: NaiveDate,
        procedure_type_id: String,
        fund_id: Option<String>,
        amount: i64,
    ) -> Self {
        Self {
            date,
            procedure_type_id,
            fund_id,
            amount,
        }
    }
}

/// PRO-263 — the reserved type counts as none.
fn proposable(procedure_type_id: Option<String>) -> Option<String> {
    procedure_type_id.filter(|id| id != RESERVED_PROCEDURE_TYPE_ID)
}

/// PAT-015, FPA-245 — of the patients holding an SSN, the first who is not this one: the
/// SSN is then another patient's, and this one may not take it.
pub fn other_ssn_holder<'a>(
    holder_ids: impl IntoIterator<Item = &'a String>,
    patient_id: &str,
) -> Option<&'a String> {
    holder_ids.into_iter().find(|holder| *holder != patient_id)
}

/// Patient aggregate root
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct Patient {
    pub id: String,
    pub is_anonymous: bool,
    pub name: Option<String>,
    pub ssn: Option<String>,

    /// Temporary ID used during batch imports to map temp_id → real_id
    /// None for patients created through regular API
    /// Some(uuid) for patients created via Excel import
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temp_id: Option<String>,

    /// Tracking fields for procedure defaults
    /// Updated when new procedures are created, used to pre-populate procedure form
    pub latest_procedure_type: Option<String>, // Procedure Type ID (UUID) for fast lookup
    pub latest_fund: Option<String>, // Fund ID (UUID) for fast lookup
    #[specta(type = Option<String>)]
    pub latest_date: Option<NaiveDate>, // Latest procedure date for chronological comparison
    pub latest_procedure_amount: Option<i64>, // Amount of latest procedure in thousandths of a euro
}

impl Patient {
    /// Creates a new Patient with validation and generates ID. The name and the
    /// SSN are read as for an edit.
    pub fn new(
        is_anonymous: bool,
        name: Option<String>,
        ssn: Option<String>,
    ) -> Result<Self, PatientError> {
        let (name, ssn) = Self::read_input(name, ssn);
        Self::validate(&name, is_anonymous, &ssn)?;

        Ok(Self {
            id: Uuid::new_v4().to_string(),
            is_anonymous,
            name,
            ssn,
            temp_id: None,
            latest_procedure_type: None,
            latest_fund: None,
            latest_date: None,
            latest_procedure_amount: None,
        })
    }

    /// Creates a new Patient from batch import with temporary ID.
    pub fn new_with_temp_id(
        is_anonymous: bool,
        name: Option<String>,
        ssn: Option<String>,
        temp_id: String,
    ) -> Result<Self, PatientError> {
        Self::validate(&name, is_anonymous, &ssn)?;

        Ok(Self {
            id: Uuid::new_v4().to_string(),
            is_anonymous,
            name,
            ssn,
            temp_id: Some(temp_id),
            latest_procedure_type: None,
            latest_fund: None,
            latest_date: None,
            latest_procedure_amount: None,
        })
    }

    /// PDF auto-correction: the SSN a fund statement gives for this patient
    /// replaces the stored one — the statement is authoritative.
    pub fn correct_ssn(&mut self, ssn: String) {
        self.ssn = Some(ssn);
    }

    /// A blank SSN counts as none.
    fn has_ssn(&self) -> bool {
        self.ssn
            .as_deref()
            .is_some_and(|ssn| !ssn.trim().is_empty())
    }

    /// FPA-242 — this patient takes the SSN of a linked negative line only when
    /// they have none. True when they took it.
    pub fn take_missing_ssn(&mut self, ssn: &str) -> bool {
        if self.has_ssn() {
            return false;
        }
        self.ssn = Some(ssn.to_string());
        true
    }

    /// PDU-022, PDU-023 — what this patient becomes when `other` is merged into
    /// it: it takes the other's INS when it has none, and the other's
    /// latest-procedure defaults when those are more recent. When one of the two
    /// has no type to propose, it is the other's (PRO-263).
    pub fn absorb(mut self, other: &Patient) -> Self {
        if !self.has_ssn() {
            self.ssn = other.ssn.clone();
        }
        let other_type = other.latest_procedure_type.clone();
        if other.latest_date > self.latest_date {
            self.latest_date = other.latest_date;
            self.latest_procedure_type = other_type.or(self.latest_procedure_type);
            self.latest_fund = other.latest_fund.clone();
            self.latest_procedure_amount = other.latest_procedure_amount;
        } else {
            self.latest_procedure_type = self.latest_procedure_type.or(other_type);
        }
        self
    }

    /// PRO-260 — a procedure becomes the latest one when it is strictly more recent
    /// than the one known, or when none is; a negative one never does (PRO-261). One of
    /// the reserved type keeps the type known (PRO-263). True when it did.
    pub fn record_procedure(&mut self, procedure: LatestProcedure) -> bool {
        let is_older = (self.latest_date).is_some_and(|latest| procedure.date <= latest);
        if is_older || !procedure.is_followed() {
            return false;
        }
        let proposed = if procedure.has_proposed_type() {
            Some(procedure.procedure_type_id.clone())
        } else {
            self.latest_procedure_type.take()
        };
        self.set_latest_procedure(Some(&procedure), proposed);
        true
    }

    /// PRO-270, EXI-190 — the latest procedure is found again among those left, or cleared
    /// when none is, the negative ones aside (PRO-261). They are given as they were
    /// recorded: on one date, the first wins. The type is that of the most recent one of
    /// another type than the reserved one (PRO-263). True when a field changed.
    pub fn recompute_latest_procedure(
        &mut self,
        left: impl IntoIterator<Item = LatestProcedure>,
    ) -> bool {
        let followed: Vec<_> = (left.into_iter())
            .filter(LatestProcedure::is_followed)
            .collect();
        let typed = followed.iter().filter(|p| p.has_proposed_type());
        let proposed = most_recent(typed).map(|p| p.procedure_type_id.clone());
        let before = self.clone();
        self.set_latest_procedure(most_recent(followed.iter()), proposed);
        !self.has_same_latest_procedure(&before)
    }

    fn has_same_latest_procedure(&self, other: &Patient) -> bool {
        self.latest_date == other.latest_date
            && self.latest_procedure_amount == other.latest_procedure_amount
            && self.latest_fund == other.latest_fund
            && self.latest_procedure_type == other.latest_procedure_type
    }

    fn set_latest_procedure(
        &mut self,
        latest: Option<&LatestProcedure>,
        proposed_type: Option<String>,
    ) {
        self.latest_date = latest.map(|l| l.date);
        self.latest_procedure_amount = latest.map(|l| l.amount);
        self.latest_fund = latest.and_then(|l| l.fund_id.clone());
        self.latest_procedure_type = proposed_type;
    }

    /// What this stored patient becomes when a user edits its name and SSN, read by
    /// `read_input`, everything else kept. A name is always required; an SSN is
    /// validated only when the edit changes it — one stored before the rule existed
    /// must not block the correction of the name (PAT-031).
    pub fn edit(&self, name: Option<String>, ssn: Option<String>) -> Result<Self, PatientError> {
        let (name, ssn) = Self::read_input(name, ssn);
        Self::validate_name(&name, self.is_anonymous)?;
        let edited = Self {
            name,
            ssn,
            ..self.clone()
        };
        if edited.changed_ssn_from(self).is_some() {
            Self::validate_ssn(&edited.ssn)?;
        }
        Ok(edited)
    }

    /// PAT-026 — what this stored patient becomes with the SSN typed for it, or none when it has
    /// one already or none was typed.
    pub(crate) fn completed_with(
        &self,
        typed_ssn: Option<String>,
    ) -> Result<Option<Self>, PatientError> {
        let (_, typed_ssn) = Self::read_input(None, typed_ssn);
        if self.has_ssn() || typed_ssn.is_none() {
            return Ok(None);
        }
        self.edit(self.name.clone(), typed_ssn).map(Some)
    }

    /// The SSN of this edited patient, when it is not the one `stored` holds. The
    /// stored one is read as a typed one: a stray space in it is no change (PAT-032).
    pub(crate) fn changed_ssn_from(&self, stored: &Patient) -> Option<&str> {
        let (_, stored) = Self::read_input(None, stored.ssn.clone());
        self.ssn
            .as_deref()
            .filter(|ssn| stored.as_deref() != Some(*ssn))
    }

    /// Restores a Patient from database storage (no validation).
    /// Data from storage is already validated. A reserved type an earlier version stored
    /// as the latest counts as none (PRO-263).
    #[allow(clippy::too_many_arguments, reason = "one argument per field")]
    pub fn restore(
        id: String,
        is_anonymous: bool,
        name: Option<String>,
        ssn: Option<String>,
        latest_procedure_type: Option<String>,
        latest_fund: Option<String>,
        latest_date: Option<NaiveDate>,
        latest_procedure_amount: Option<i64>,
    ) -> Self {
        Self {
            id,
            is_anonymous,
            name,
            ssn,
            temp_id: None,
            latest_procedure_type: proposable(latest_procedure_type),
            latest_fund,
            latest_date,
            latest_procedure_amount,
        }
    }

    /// What a form sent, as the domain reads it: the name trimmed (PAT-011), the SSN
    /// without any whitespace (PAT-013A), a blank one as none (PAT-012).
    fn read_input(name: Option<String>, ssn: Option<String>) -> (Option<String>, Option<String>) {
        let name = name.map(|name| name.trim().to_string());
        let ssn = ssn
            .map(|ssn| ssn.split_whitespace().collect::<String>())
            .filter(|ssn| !ssn.is_empty());
        (name, ssn)
    }

    /// Validates patient fields.
    fn validate(
        name: &Option<String>,
        is_anonymous: bool,
        ssn: &Option<String>,
    ) -> Result<(), PatientError> {
        Self::validate_name(name, is_anonymous)?;
        Self::validate_ssn(ssn)
    }

    fn validate_name(name: &Option<String>, is_anonymous: bool) -> Result<(), PatientError> {
        if !is_anonymous {
            match name {
                Some(n) if n.trim().is_empty() => return Err(PatientError::NameEmpty),
                None => return Err(PatientError::NonAnonymousRequiresName),
                _ => {}
            }
        }
        Ok(())
    }

    fn validate_ssn(ssn: &Option<String>) -> Result<(), PatientError> {
        if let Some(s) = ssn {
            // 13 ASCII digits: `is_numeric` would also accept other scripts' digits.
            if s.len() != 13 || !s.bytes().all(|b| b.is_ascii_digit()) {
                return Err(PatientError::InvalidSsn);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "domain_tests.rs"]
mod tests;
