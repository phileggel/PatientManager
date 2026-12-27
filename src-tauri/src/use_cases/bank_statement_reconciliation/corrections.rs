//! The corrections of the draft: what the user changes, replayed in order (BAS-062 to BAS-066,
//! BAS-090 to BAS-094, BAS-113).

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::context::fund::{FundError, FundPaymentGroup};
use crate::context::procedure::OpenProcedureCandidate;
use crate::use_cases::bank_statement_reconciliation::{
    cover::{CoverExtent, LineCover},
    error::{BankStatementReconciliationError, BankStatementReconciliationTask},
    reconciliation::{auto_match, BankStatementReconciliationRepos, WorkingLine},
};

/// A user correction, replayed in order by `compute_reconciliation` / validate.
/// The list is given in the order the corrections were made; the engine drops
/// the superseded ones itself (BAS-064A).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
#[serde(tag = "type")]
pub enum BankStatementCorrection {
    /// BAS-066 / BAS-030 — link a label to a fund or mark it rejected.
    LinkFund {
        bank_label: String,
        assignment: FundAssignment,
    },
    /// BAS-090 — assign 1..N groups to a line (empty = unassign).
    AssignGroups {
        line_id: String,
        group_ids: Vec<String>,
    },
    /// BAS-113 — assign 1..N open procedures to a line (empty = unassign).
    /// Mutually exclusive with `AssignGroups` per line (correction-list cascade).
    AssignProcedures {
        line_id: String,
        procedure_ids: Vec<String>,
    },
    /// BAS-092 — acknowledge the uncovered remainder on a partial line.
    AcknowledgeRemainder { line_id: String },
}

/// BAS-030/066 — typed fund assignment; avoids the `"REJECTED"` string
/// sentinel used on the old wire surface (ADR-001 tightening).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
#[serde(tag = "type")]
pub enum FundAssignment {
    Fund { fund_id: String },
    Rejected,
}

/// Replay the corrections in order (BAS-064): each one replaces what an earlier one set on
/// its line or label (BAS-064A).
pub(super) fn replay(
    corrections: &[BankStatementCorrection],
    lines: &mut [WorkingLine],
    repos: &BankStatementReconciliationRepos<'_>,
    consumed: &mut HashSet<String>,
    consumed_procedures: &mut HashSet<String>,
) -> Result<(), BankStatementReconciliationError> {
    for correction in corrections {
        match correction {
            BankStatementCorrection::LinkFund {
                bank_label,
                assignment,
            } => {
                if let FundAssignment::Fund { fund_id } = assignment {
                    if !repos.funds.iter().any(|f| &f.id == fund_id) {
                        return Err(FundError::FundNotFound.into());
                    }
                }
                apply_link_fund(
                    lines,
                    repos.groups,
                    consumed,
                    consumed_procedures,
                    bank_label,
                    assignment,
                );
            }
            BankStatementCorrection::AssignGroups { line_id, group_ids } => {
                apply_assign_groups(
                    lines,
                    repos.groups,
                    consumed,
                    consumed_procedures,
                    line_id,
                    group_ids,
                )?;
            }
            BankStatementCorrection::AssignProcedures {
                line_id,
                procedure_ids,
            } => {
                apply_assign_procedures(
                    lines,
                    repos.open_procedures,
                    consumed,
                    consumed_procedures,
                    line_id,
                    procedure_ids,
                )?;
            }
            BankStatementCorrection::AcknowledgeRemainder { line_id } => {
                apply_acknowledge_remainder(lines, line_id)?;
            }
        }
    }
    Ok(())
}

/// BAS-066 — link or reject all lines sharing `bank_label`, then re-run the
/// auto-match so newly-resolved lines that now hit an eligible group resolve to
/// Matched.
fn apply_link_fund(
    lines: &mut [WorkingLine],
    groups: &[FundPaymentGroup],
    consumed: &mut HashSet<String>,
    consumed_procedures: &mut HashSet<String>,
    bank_label: &str,
    assignment: &FundAssignment,
) {
    for line in lines.iter_mut() {
        // BAS-066 — a link leaves out the lines already recorded.
        if line.credit_line.label != bank_label || line.recorded {
            continue;
        }
        match assignment {
            FundAssignment::Fund { fund_id } => {
                // BAS-066B (owner, 2026-11-15) — linking to a DIFFERENT fund
                // starts the line again: its groups (auto-matched or assigned)
                // and procedures return to their pools, its acknowledgment and
                // its hold go (BAS-062A); the auto-match below re-runs under the
                // new fund. The same fund changes nothing.
                if line.fund_id.as_ref() != Some(fund_id) {
                    for gid in line.assigned_group_ids.drain(..) {
                        consumed.remove(&gid);
                    }
                    for pid in line.assigned_procedure_ids.drain(..) {
                        consumed_procedures.remove(&pid);
                    }
                    line.auto_match_overridden = false;
                    line.remainder_acknowledged = false;
                }
                line.fund_id = Some(fund_id.clone());
                line.rejected = false;
            }
            FundAssignment::Rejected => {
                // BAS-066C — a rejected line rejected again keeps what it has.
                if line.rejected {
                    continue;
                }
                // Release any previously assigned settlement items and reject
                // the line.
                for gid in line.assigned_group_ids.drain(..) {
                    consumed.remove(&gid);
                }
                for pid in line.assigned_procedure_ids.drain(..) {
                    consumed_procedures.remove(&pid);
                }
                line.fund_id = None;
                line.rejected = true;
                line.auto_match_overridden = false;
                line.remainder_acknowledged = false;
            }
        }
    }
    // Re-attempt auto-match for the freshly-linked lines (BAS-066).
    auto_match(lines, groups, consumed);
}

/// BAS-064 — the line a correction names: an unknown one is refused, and one already
/// recorded.
fn correctable_line<'a>(
    lines: &'a mut [WorkingLine],
    line_id: &str,
) -> Result<&'a mut WorkingLine, BankStatementReconciliationTask> {
    let line = lines
        .iter_mut()
        .find(|l| l.line_id == line_id)
        .ok_or(BankStatementReconciliationTask::LineNotFound)?;
    if line.recorded {
        return Err(BankStatementReconciliationTask::LineAlreadyRecorded);
    }
    Ok(line)
}

/// BAS-067/090/091/094 — assign an explicit set of groups to one line. Empty
/// `group_ids` unassigns (BAS-062). Rejects ineligible, already-consumed, or
/// overflowing assignments with a typed error; the reconciliation is left unchanged on
/// rejection (validation precedes mutation).
fn apply_assign_groups(
    lines: &mut [WorkingLine],
    groups: &[FundPaymentGroup],
    consumed: &mut HashSet<String>,
    consumed_procedures: &mut HashSet<String>,
    line_id: &str,
    group_ids: &[String],
) -> Result<(), BankStatementReconciliationError> {
    let line = correctable_line(lines, line_id)?;

    // A label must be linked before groups can be assigned (BAS-066 ordering);
    // an unlinked line would stay NeedsLink with dangling assignments.
    if line.fund_id.is_none() && !group_ids.is_empty() {
        return Err(BankStatementReconciliationTask::GroupNotEligible.into());
    }

    let line_amount = line.credit_line.amount;
    let currently_assigned: HashSet<String> = line.assigned_group_ids.iter().cloned().collect();

    // Validate the whole requested set before mutating anything.
    let mut amounts: Vec<i64> = Vec::new();
    for gid in group_ids {
        let group = groups
            .iter()
            .find(|g| &g.id == gid)
            .ok_or(BankStatementReconciliationTask::GroupNotEligible)?;

        // BAS-090 / BAS-090A eligibility: of the line's fund (owner, 2026-11-15
        // — no cross-fund match; a wrong label is linked again, BAS-066B), and
        // not locked / settled.
        if group.is_locked || line.fund_id.as_deref() != Some(group.fund_id.as_str()) {
            return Err(BankStatementReconciliationTask::GroupNotEligible.into());
        }

        // BAS-051/BAS-090 — no date bound on manual assignment: the human
        // making the correction may pick a group of any age (slow funds).

        // BAS-067: a group consumed by another line cannot be reassigned here.
        if consumed.contains(gid) && !currently_assigned.contains(gid) {
            return Err(BankStatementReconciliationTask::GroupAlreadyConsumed.into());
        }

        amounts.push(group.total_amount);
    }

    // BAS-094: the assigned total may never exceed the line amount.
    if LineCover::of(line_amount, &amounts).extent == CoverExtent::Over {
        return Err(BankStatementReconciliationTask::AssignmentOverflow.into());
    }

    // Commit (BAS-064A): the new set replaces the line's earlier settlement
    // items of BOTH kinds (BAS-113 mutual exclusion) and its acknowledged
    // remainder, whose implied size changed (BAS-092).
    for gid in line.assigned_group_ids.drain(..) {
        consumed.remove(&gid);
    }
    for pid in line.assigned_procedure_ids.drain(..) {
        consumed_procedures.remove(&pid);
    }
    for gid in group_ids {
        consumed.insert(gid.clone());
    }
    line.assigned_group_ids = group_ids.to_vec();
    line.auto_match_overridden = true;
    line.remainder_acknowledged = false;

    Ok(())
}

/// BAS-113/094 — assign an explicit set of open procedures to one line. Empty
/// `procedure_ids` unassigns (BAS-062 override semantics, including precedence
/// over the line's auto-match). Rejects ineligible, already-consumed, or
/// overflowing assignments with a typed error; the reconciliation is left
/// unchanged on rejection (validation precedes mutation).
fn apply_assign_procedures(
    lines: &mut [WorkingLine],
    open_procedures: &HashMap<String, Vec<OpenProcedureCandidate>>,
    consumed_groups: &mut HashSet<String>,
    consumed_procedures: &mut HashSet<String>,
    line_id: &str,
    procedure_ids: &[String],
) -> Result<(), BankStatementReconciliationError> {
    let line = correctable_line(lines, line_id)?;

    // Procedures are scoped to the linked fund (BAS-111/112): an unlinked
    // line has no candidate pool at all.
    if line.fund_id.is_none() && !procedure_ids.is_empty() {
        return Err(BankStatementReconciliationTask::ProcedureNotEligible.into());
    }
    let pool: &[OpenProcedureCandidate] = line
        .fund_id
        .as_ref()
        .and_then(|fund_id| open_procedures.get(fund_id))
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    let line_amount = line.credit_line.amount;
    let currently_assigned: HashSet<String> = line.assigned_procedure_ids.iter().cloned().collect();

    // Validate the whole requested set before mutating anything.
    let mut amounts: Vec<i64> = Vec::new();
    for pid in procedure_ids {
        // BAS-113 eligibility: unknown / not-open / wrong-fund all reduce to
        // "not in the line's fund pool" (the pool already applies BAS-112).
        let candidate = pool
            .iter()
            .find(|c| &c.procedure_id == pid)
            .ok_or(BankStatementReconciliationTask::ProcedureNotEligible)?;

        // BAS-113: a procedure consumed by another line cannot be reassigned here.
        if consumed_procedures.contains(pid) && !currently_assigned.contains(pid) {
            return Err(BankStatementReconciliationTask::ProcedureAlreadyConsumed.into());
        }

        amounts.push(candidate.billed_amount);
    }

    // BAS-094 (reused verbatim): the assigned total may never exceed the line amount.
    if LineCover::of(line_amount, &amounts).extent == CoverExtent::Over {
        return Err(BankStatementReconciliationTask::AssignmentOverflow.into());
    }

    // Commit (BAS-064A): the new set replaces the line's earlier settlement
    // items of BOTH kinds — an auto-matched group included (BAS-113) — and its
    // acknowledged remainder (BAS-092).
    for gid in line.assigned_group_ids.drain(..) {
        consumed_groups.remove(&gid);
    }
    for pid in line.assigned_procedure_ids.drain(..) {
        consumed_procedures.remove(&pid);
    }
    for pid in procedure_ids {
        consumed_procedures.insert(pid.clone());
    }
    line.assigned_procedure_ids = procedure_ids.to_vec();
    line.auto_match_overridden = true;
    line.remainder_acknowledged = false;

    Ok(())
}

/// BAS-092 — acknowledge the uncovered remainder on a line.
fn apply_acknowledge_remainder(
    lines: &mut [WorkingLine],
    line_id: &str,
) -> Result<(), BankStatementReconciliationError> {
    let line = correctable_line(lines, line_id)?;
    line.remainder_acknowledged = true;
    Ok(())
}
