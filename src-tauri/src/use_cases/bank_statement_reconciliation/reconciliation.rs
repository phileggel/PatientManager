//! Reconciliation model and recompute engine for the unified bank reconciliation
//! list (BAS-060–069, BAS-090–094).
//!
//! `compute_reconciliation` is the sole entry point: it is a pure read-only function
//! that derives the full `BankStatementReconciliation` from the parsed statement plus
//! an ordered list of user corrections, without writing anything to the
//! database.

use std::collections::{HashMap, HashSet};

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::context::fund::{Fund, FundError, FundPaymentGroup};
use crate::context::procedure::OpenProcedureCandidate;
use crate::use_cases::bank_statement_reconciliation::{
    bank_pdf_codec::{BankStatementCreditLine, BankStatementParseResult},
    error::{BankStatementReconciliationError, BankStatementReconciliationTask},
    label_mapping_repo::BankFundLabelMapping,
    orchestrator::MAX_DATE_OFFSET_DAYS,
};

// =============================================================================
// Wire types — contract (BAS-060–102)
// =============================================================================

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

/// The recomputed reconciliation state: every statement line with its status
/// (BAS-061), candidate proposals, and running coverage totals.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct BankStatementReconciliation {
    /// All lines in document order (BAS-060).
    pub lines: Vec<BankStatementLine>,
    /// BAS-069 — count of lines whose status is Matched or Rejected.
    pub resolved_count: u32,
    /// BAS-069 — count of lines still needing correction.
    pub needs_correction_count: u32,
    /// The recap the screen shows before validate: a view of the lines, no
    /// business rule of its own (owner, 2026-11-15); see the contract.
    pub recap: BankStatementRecap,
}

/// The recap of the draft — a view of its lines (owner, 2026-11-15, #695).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct BankStatementRecap {
    /// Matched lines with at least one settlement item (not left aside).
    pub lines_taken_count: u32,
    /// Σ the full amounts of those lines, remainders included.
    pub total_amount: i64,
    /// Those lines whose items cover less than their amount, in document
    /// order.
    pub partly_paid_lines: Vec<BankStatementPartlyPaidLine>,
    /// The first day of the statement's period (ISO date), when the parse
    /// read it (BAS-020).
    pub period_start: Option<String>,
    /// The last day of the statement's period (ISO date), when the parse
    /// read it.
    pub period_end: Option<String>,
    /// `YYYY-MM` when the period covers exactly one calendar month.
    pub period_month: Option<String>,
}

/// One line of the recap with an acknowledged remainder (BAS-092).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct BankStatementPartlyPaidLine {
    pub line_id: String,
    pub credit_line: BankStatementCreditLine,
    pub fund_id: String,
    pub covered_amount: i64,
    pub remainder_amount: i64,
}

/// One bank credit line within the reconciliation.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct BankStatementLine {
    /// Stable id for this line within the reconciliation session.
    pub line_id: String,
    pub credit_line: BankStatementCreditLine,
    pub status: BankStatementLineStatus,
    /// Resolved fund once linked; absent while needs-link.
    pub fund_id: Option<String>,
    /// 0..N assigned group ids (BAS-090).
    pub assigned_group_ids: Vec<String>,
    /// 0..N assigned open-procedure ids (BAS-113); mutually exclusive with
    /// `assigned_group_ids` per line.
    pub assigned_procedure_ids: Vec<String>,
    /// Σ assigned settlement-item amounts — group totals or procedure billed
    /// amounts (BAS-091/113).
    pub covered_amount: i64,
    /// BAS-092 — true when the user acknowledged the remainder.
    pub remainder_acknowledged: bool,
    /// BAS-068 — ranked candidate groups for needs-group / partial, of the
    /// line's fund only (BAS-090); not date-bounded.
    pub candidate_groups: Vec<BankStatementCandidate>,
    /// BAS-112 — the linked fund's open procedures, oldest first; empty while
    /// needs-link (the pool is scoped to the linked fund).
    pub candidate_procedures: Vec<BankStatementProcedureCandidate>,
    /// BAS-032/066 — heuristic suggestion for the link-fund modal.
    pub suggested_fund_id: Option<String>,
    pub suggested_fund_name: Option<String>,
}

/// BAS-061 — the six per-line statuses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum BankStatementLineStatus {
    /// Fully covered: auto-matched 1:1, or Σ groups (+ acknowledged remainder) == line amount.
    Matched,
    /// Label not yet linked to a fund.
    NeedsLink,
    /// Fund known, zero groups assigned, at least one eligible candidate.
    NeedsGroup,
    /// 1+ groups assigned but line not fully covered and no remainder acknowledged.
    Partial,
    /// Label marked not-a-fund-payment (BAS-030).
    Rejected,
    /// Fund known, zero groups assigned, no eligible candidate, not acknowledged.
    Unresolved,
}

/// BAS-068 — one ranked candidate group for an unresolved or partial line.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct BankStatementCandidate {
    pub group_id: String,
    pub fund_id: String,
    /// Resolved fund name so the candidate row is identifiable (BAS-068).
    pub fund_name: String,
    pub payment_date: String,
    pub total_amount: i64,
    /// True if this group's amount exactly matches the line amount (the
    /// recomposition basis — see `finalize_line`).
    pub is_exact_amount: bool,
}

/// BAS-112 — one open-procedure candidate for a linked line's procedure scope.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct BankStatementProcedureCandidate {
    pub procedure_id: String,
    /// Patient display name, resolved for the candidate row; empty when the
    /// patient is anonymous.
    pub patient_name: String,
    pub procedure_date: String,
    /// The billed amount — the only amount this flow knows (BAS-117).
    pub billed_amount: i64,
    /// True if the billed amount exactly matches the line amount.
    pub is_exact_amount: bool,
}

// =============================================================================
// Repositories needed by compute_reconciliation (read-only)
// =============================================================================

/// All repositories needed by `compute_reconciliation` in one struct so the signature
/// stays manageable.
pub struct BankStatementReconciliationRepos<'a> {
    pub mappings: &'a [BankFundLabelMapping],
    pub groups: &'a [FundPaymentGroup],
    /// Every known fund. Used to reject a `LinkFund` correction that references a
    /// fund that does not exist (`FundNotFound`) and to drive the heuristic
    /// fund suggestion on unmapped labels (BAS-032).
    pub funds: &'a [Fund],
    /// The open procedures of every known fund keyed by fund id (BAS-112) —
    /// the procedure-scope candidate pool for linked lines.
    pub open_procedures: &'a HashMap<String, Vec<OpenProcedureCandidate>>,
}

// =============================================================================
// compute_reconciliation
// =============================================================================

/// Internal working state for one line while the corrections are replayed.
struct WorkingLine {
    line_id: String,
    credit_line: BankStatementCreditLine,
    /// Some(fund_id) when linked to a fund, None when not yet linked.
    fund_id: Option<String>,
    /// True when the label was explicitly rejected (BAS-030).
    rejected: bool,
    assigned_group_ids: Vec<String>,
    assigned_procedure_ids: Vec<String>,
    /// True while an assignment correction, even an empty one, applies to this line:
    /// it takes precedence over the auto-match (BAS-062A).
    auto_match_overridden: bool,
    remainder_acknowledged: bool,
    /// Parsed credit-line date (None when the date string is malformed).
    line_date: Option<NaiveDate>,
    suggested_fund_id: Option<String>,
    suggested_fund_name: Option<String>,
}

/// A line as the saved mappings leave it, before any match (BAS-061).
fn seed_line(
    idx: usize,
    cl: &BankStatementCreditLine,
    repos: &BankStatementReconciliationRepos<'_>,
) -> WorkingLine {
    let mapping = repos.mappings.iter().find(|m| m.bank_label == cl.label);
    let (fund_id, rejected) = match mapping {
        Some(m) => match &m.fund_id {
            Some(fid) => (Some(fid.clone()), false),
            None => (None, true), // NULL fund_id = rejected (BAS-030).
        },
        None => (None, false),
    };
    // BAS-032 — for an unmapped label (no saved mapping), run the
    // heuristic to surface a suggestion for the link-fund modal.
    let (suggested_fund_id, suggested_fund_name) = match mapping {
        None => suggest_fund(&cl.label, repos.funds),
        Some(_) => (None, None),
    };
    WorkingLine {
        line_id: format!("line-{idx}"),
        line_date: NaiveDate::parse_from_str(&cl.date, "%Y-%m-%d").ok(),
        credit_line: cl.clone(),
        fund_id,
        rejected,
        assigned_group_ids: Vec::new(),
        assigned_procedure_ids: Vec::new(),
        auto_match_overridden: false,
        remainder_acknowledged: false,
        suggested_fund_id,
        suggested_fund_name,
    }
}

/// Compute the full reconciliation as a pure function of the parsed
/// statement plus an ordered list of user corrections (BAS-064).
///
/// Read-only — no DB writes.
pub fn compute_reconciliation(
    parse_result: &BankStatementParseResult,
    repos: &BankStatementReconciliationRepos<'_>,
    corrections: &[BankStatementCorrection],
) -> Result<BankStatementReconciliation, BankStatementReconciliationError> {
    // --- 1. Seed working lines from saved mappings (BAS-061). ---
    let mut lines: Vec<WorkingLine> = parse_result
        .credit_lines
        .iter()
        .enumerate()
        .map(|(idx, line)| seed_line(idx, line, repos))
        .collect();

    // `consumed` tracks every group already assigned to a line (BAS-067);
    // `consumed_procedures` mirrors it for open procedures (BAS-113).
    let mut consumed: HashSet<String> = HashSet::new();
    let mut consumed_procedures: HashSet<String> = HashSet::new();

    // --- 2. Initial auto-match (BAS-050–054). ---
    auto_match(&mut lines, repos.groups, &mut consumed);

    // --- 3. Replay corrections in order (BAS-064): each one replaces what an
    //        earlier one set on its line or label (BAS-064A), so a replaced
    //        correction never comes back and none is refused for what it
    //        replaces. ---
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
                    &mut lines,
                    repos.groups,
                    &mut consumed,
                    &mut consumed_procedures,
                    bank_label,
                    assignment,
                );
            }
            BankStatementCorrection::AssignGroups { line_id, group_ids } => {
                apply_assign_groups(
                    &mut lines,
                    repos.groups,
                    &mut consumed,
                    &mut consumed_procedures,
                    line_id,
                    group_ids,
                )?;
            }
            BankStatementCorrection::AssignProcedures {
                line_id,
                procedure_ids,
            } => {
                apply_assign_procedures(
                    &mut lines,
                    repos.open_procedures,
                    &mut consumed,
                    &mut consumed_procedures,
                    line_id,
                    procedure_ids,
                )?;
            }
            BankStatementCorrection::AcknowledgeRemainder { line_id } => {
                apply_acknowledge_remainder(&mut lines, line_id)?;
            }
        }
    }

    // --- 4. Derive per-line status + candidates (BAS-061, BAS-068, BAS-112). ---
    let reconciliation_lines: Vec<BankStatementLine> = lines
        .iter()
        .map(|wl| {
            finalize_line(
                wl,
                repos.groups,
                repos.funds,
                repos.open_procedures,
                &consumed,
                &consumed_procedures,
            )
        })
        .collect();

    let resolved_count = reconciliation_lines
        .iter()
        .filter(|l| {
            matches!(
                l.status,
                BankStatementLineStatus::Matched | BankStatementLineStatus::Rejected
            )
        })
        .count() as u32;
    let needs_correction_count = reconciliation_lines.len() as u32 - resolved_count;

    let recap = build_recap(&reconciliation_lines, parse_result.period.as_deref());
    Ok(BankStatementReconciliation {
        lines: reconciliation_lines,
        resolved_count,
        needs_correction_count,
        recap,
    })
}

/// BAS-050–054 — auto-match resolved (fund-known, not rejected, unassigned)
/// lines against eligible unsettled groups. Exact fund + exact amount + date
/// tolerance, exclusive (a matched line and group are both locked).
///
/// Offsets are scanned nearest-first (exact-day outward to the tolerance
/// edge) so a group settles the line closest to its date; within one offset
/// pass, lines are processed oldest-first (BAS-052).
fn auto_match(
    lines: &mut [WorkingLine],
    groups: &[FundPaymentGroup],
    consumed: &mut HashSet<String>,
) {
    // Candidate line indices: fund known, not rejected, no settlement items
    // yet — a procedure-assigned line must not be re-auto-matched on the
    // post-LinkFund re-run (BAS-113 mutual exclusion) — and no assignment
    // correction holds it (BAS-062A).
    let mut order: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter(|(_, l)| {
            l.fund_id.is_some()
                && !l.rejected
                && !l.auto_match_overridden
                && l.assigned_group_ids.is_empty()
                && l.assigned_procedure_ids.is_empty()
        })
        .map(|(i, _)| i)
        .collect();
    // Oldest line first (BAS-052); lines with an unparseable date sort last.
    let dates: Vec<Option<NaiveDate>> = lines.iter().map(|l| l.line_date).collect();
    order.sort_by(|&a, &b| dates.get(a).cmp(&dates.get(b)));

    // Nearest offset first: a group settles the line closest to its date, and
    // within one offset pass the oldest line goes first (BAS-052). Descending
    // offsets would let a farther line steal a group from an older nearer one.
    for offset in 0..=MAX_DATE_OFFSET_DAYS {
        for &idx in &order {
            let Some(line) = lines.get(idx) else {
                continue;
            };
            if !line.assigned_group_ids.is_empty() {
                continue; // already matched at a wider offset
            }
            let (Some(line_date), Some(fund_id)) = (line.line_date, line.fund_id.clone()) else {
                continue;
            };
            let amount = line.credit_line.amount;

            let matched = groups
                .iter()
                .find(|g| {
                    !g.is_locked
                        && !consumed.contains(&g.id)
                        && g.fund_id == fund_id
                        && g.total_amount == amount
                        && (line_date - g.payment_date).num_days() == offset
                })
                .map(|g| g.id.clone());

            if let (Some(group_id), Some(line)) = (matched, lines.get_mut(idx)) {
                line.assigned_group_ids.push(group_id.clone());
                // BAS-066D — the match replaces a remainder acknowledged alone,
                // as an assignment does (BAS-064A, BAS-113).
                line.remainder_acknowledged = false;
                consumed.insert(group_id);
            }
        }
    }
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
        if line.credit_line.label != bank_label {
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
    let line = lines
        .iter_mut()
        .find(|l| l.line_id == line_id)
        .ok_or(BankStatementReconciliationTask::LineNotFound)?;

    // A label must be linked before groups can be assigned (BAS-066 ordering);
    // an unlinked line would stay NeedsLink with dangling assignments.
    if line.fund_id.is_none() && !group_ids.is_empty() {
        return Err(BankStatementReconciliationTask::GroupNotEligible.into());
    }

    let line_amount = line.credit_line.amount;
    let currently_assigned: HashSet<String> = line.assigned_group_ids.iter().cloned().collect();

    // Validate the whole requested set before mutating anything.
    let mut total: i64 = 0;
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

        total += group.total_amount;
    }

    // BAS-094: the assigned total may never exceed the line amount.
    if total > line_amount {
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
    let line = lines
        .iter_mut()
        .find(|l| l.line_id == line_id)
        .ok_or(BankStatementReconciliationTask::LineNotFound)?;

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
    let mut total: i64 = 0;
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

        total += candidate.billed_amount;
    }

    // BAS-094 (reused verbatim): the assigned total may never exceed the line amount.
    if total > line_amount {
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
    let line = lines
        .iter_mut()
        .find(|l| l.line_id == line_id)
        .ok_or(BankStatementReconciliationTask::LineNotFound)?;
    line.remainder_acknowledged = true;
    Ok(())
}

/// Derive the final `BankStatementLine` (status + candidate proposals) from the
/// working state (BAS-061, BAS-068).
fn finalize_line(
    wl: &WorkingLine,
    groups: &[FundPaymentGroup],
    funds: &[Fund],
    open_procedures: &HashMap<String, Vec<OpenProcedureCandidate>>,
    consumed: &HashSet<String>,
    consumed_procedures: &HashSet<String>,
) -> BankStatementLine {
    let line_amount = wl.credit_line.amount;
    // BAS-091/113 — settlement-item-agnostic balance: group totals when groups
    // are assigned, procedure billed amounts when procedures are. At most one
    // kind is non-empty per line (BAS-113 mutual exclusion).
    let procedure_pool: &[OpenProcedureCandidate] = wl
        .fund_id
        .as_ref()
        .and_then(|fund_id| open_procedures.get(fund_id))
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let covered_amount: i64 = wl
        .assigned_group_ids
        .iter()
        .filter_map(|gid| groups.iter().find(|g| &g.id == gid))
        .map(|g| g.total_amount)
        .sum::<i64>()
        + wl.assigned_procedure_ids
            .iter()
            .filter_map(|pid| procedure_pool.iter().find(|c| &c.procedure_id == pid))
            .map(|c| c.billed_amount)
            .sum::<i64>();

    // BAS-068 — the candidate lists support RECOMPOSING the assignment: the
    // line's own assigned items reappear (hosts pre-select them) and the
    // amount filter runs against the full line amount, not the yet-uncovered
    // remainder. Assignment corrections replace the set (BAS-062); the
    // overflow guard (BAS-094) bounds the recomposed total.
    let consumed_by_others: HashSet<String> = consumed
        .iter()
        .filter(|id| !wl.assigned_group_ids.contains(id))
        .cloned()
        .collect();
    let candidate_groups = candidate_groups(wl, groups, funds, &consumed_by_others, line_amount);
    // BAS-112 — the linked fund's open procedures, repo order preserved
    // (oldest first, id tiebreak); minus those consumed by OTHER lines. Not
    // ceiling-filtered: the billed amount is what it is, and the exact flag +
    // overflow guard carry the amount semantics (BAS-117 accepted dead-end).
    let candidate_procedures: Vec<BankStatementProcedureCandidate> = procedure_pool
        .iter()
        .filter(|c| {
            !consumed_procedures.contains(&c.procedure_id)
                || wl.assigned_procedure_ids.contains(&c.procedure_id)
        })
        .map(|c| BankStatementProcedureCandidate {
            procedure_id: c.procedure_id.clone(),
            patient_name: c.patient_name.clone().unwrap_or_default(),
            procedure_date: c.procedure_date.format("%Y-%m-%d").to_string(),
            billed_amount: c.billed_amount,
            is_exact_amount: c.billed_amount == line_amount,
        })
        .collect();

    let has_assignment = !wl.assigned_group_ids.is_empty() || !wl.assigned_procedure_ids.is_empty();
    let status = if wl.rejected {
        BankStatementLineStatus::Rejected
    } else if wl.fund_id.is_none() {
        BankStatementLineStatus::NeedsLink
    } else if has_assignment {
        if covered_amount == line_amount || wl.remainder_acknowledged {
            BankStatementLineStatus::Matched
        } else {
            BankStatementLineStatus::Partial
        }
    } else if wl.remainder_acknowledged {
        // BAS-123B — a zero-item acknowledged remainder resolves the line
        // (left aside), even when candidates exist.
        BankStatementLineStatus::Matched
    } else {
        // Fund known, nothing assigned: NeedsGroup if a candidate of EITHER
        // kind exists (settlement-item-agnostic, BAS-061/116), else Unresolved.
        if candidate_groups.is_empty() && candidate_procedures.is_empty() {
            BankStatementLineStatus::Unresolved
        } else {
            BankStatementLineStatus::NeedsGroup
        }
    };

    BankStatementLine {
        line_id: wl.line_id.clone(),
        credit_line: wl.credit_line.clone(),
        status,
        fund_id: wl.fund_id.clone(),
        assigned_group_ids: wl.assigned_group_ids.clone(),
        assigned_procedure_ids: wl.assigned_procedure_ids.clone(),
        covered_amount,
        remainder_acknowledged: wl.remainder_acknowledged,
        candidate_groups,
        candidate_procedures,
        suggested_fund_id: wl.suggested_fund_id.clone(),
        suggested_fund_name: wl.suggested_fund_name.clone(),
    }
}

/// BAS-068 — eligible candidate groups for a line: same fund, not
/// locked/consumed, amount ≤ `amount_ceiling` (the full line amount — the
/// recomposition basis, see `finalize_line`); NOT date-bounded (BAS-051
/// manual path). Ordered most recent payment first.
fn candidate_groups(
    wl: &WorkingLine,
    groups: &[FundPaymentGroup],
    funds: &[Fund],
    consumed: &HashSet<String>,
    amount_ceiling: i64,
) -> Vec<BankStatementCandidate> {
    let Some(fund_id) = wl.fund_id.as_deref() else {
        return Vec::new();
    };
    rank_candidates(groups, funds, consumed, amount_ceiling, |g| {
        g.fund_id == fund_id
    })
}

/// Shared eligibility filter + ordering for candidate proposals (BAS-068). A
/// group is eligible when it is not locked, not already consumed, amount ≤
/// `amount_ceiling` (BAS-090), and passes the caller-supplied `fund_filter`.
/// Ordered most recent payment first (2026-07-30 field report).
fn rank_candidates(
    groups: &[FundPaymentGroup],
    funds: &[Fund],
    consumed: &HashSet<String>,
    amount_ceiling: i64,
    fund_filter: impl Fn(&FundPaymentGroup) -> bool,
) -> Vec<BankStatementCandidate> {
    let fund_names: HashMap<&str, &str> = funds
        .iter()
        .map(|f| (f.id.as_str(), f.name.as_str()))
        .collect();

    let mut candidates: Vec<BankStatementCandidate> = groups
        .iter()
        .filter(|g| {
            !g.is_locked
                && !consumed.contains(&g.id)
                && fund_filter(g)
                && g.total_amount <= amount_ceiling
        })
        .map(|g| BankStatementCandidate {
            group_id: g.id.clone(),
            fund_id: g.fund_id.clone(),
            // `repos.funds` is the complete fund list, so every group's
            // fund_id resolves; "" would mean an orphaned reference.
            fund_name: fund_names
                .get(g.fund_id.as_str())
                .map(|n| (*n).to_string())
                .unwrap_or_default(),
            payment_date: g.payment_date.format("%Y-%m-%d").to_string(),
            total_amount: g.total_amount,
            is_exact_amount: g.total_amount == amount_ceiling,
        })
        .collect();

    // BAS-068 — most recent payment first; ISO dates compare chronologically.
    candidates.sort_by(|a, b| b.payment_date.cmp(&a.payment_date));

    candidates
}

/// The recap: the matched lines with a settlement item, their full amount,
/// and those partly paid — a view of the lines, computed here so the screen
/// only renders it.
fn build_recap(lines: &[BankStatementLine], period: Option<&str>) -> BankStatementRecap {
    // Matched with at least one settlement item: a left-aside line (BAS-123B)
    // has none, a rejected one is not matched.
    let taken: Vec<&BankStatementLine> = lines
        .iter()
        .filter(|l| {
            l.status == BankStatementLineStatus::Matched
                && (!l.assigned_group_ids.is_empty() || !l.assigned_procedure_ids.is_empty())
        })
        .collect();
    let partly_paid_lines = taken
        .iter()
        .filter(|l| l.covered_amount < l.credit_line.amount)
        // A matched line always has a fund (BAS-061), so nothing is dropped here.
        .filter_map(|l| {
            l.fund_id
                .as_ref()
                .map(|fund_id| BankStatementPartlyPaidLine {
                    line_id: l.line_id.clone(),
                    credit_line: l.credit_line.clone(),
                    fund_id: fund_id.clone(),
                    covered_amount: l.covered_amount,
                    remainder_amount: l.credit_line.amount - l.covered_amount,
                })
        })
        .collect();
    let dates = period.and_then(period_dates);
    BankStatementRecap {
        lines_taken_count: taken.len() as u32,
        total_amount: taken.iter().map(|l| l.credit_line.amount).sum(),
        partly_paid_lines,
        period_start: dates.map(|(start, _)| start.format("%Y-%m-%d").to_string()),
        period_end: dates.map(|(_, end)| end.format("%Y-%m-%d").to_string()),
        period_month: dates.and_then(|(start, end)| one_month(start, end)),
    }
}

/// The two dates of a period, compiled once rather than on every recompute.
static PERIOD_DATES: std::sync::LazyLock<Option<regex::Regex>> = std::sync::LazyLock::new(|| {
    regex::Regex::new(r"(\d{2}/\d{2}/\d{4})\D+(\d{2}/\d{2}/\d{4})").ok()
});

/// The two dates of the parser's period, `du DD/MM/YYYY au DD/MM/YYYY` (BAS-020).
fn period_dates(period: &str) -> Option<(NaiveDate, NaiveDate)> {
    let caps = PERIOD_DATES.as_ref()?.captures(period)?;
    let parse = |i: usize| NaiveDate::parse_from_str(caps.get(i)?.as_str(), "%d/%m/%Y").ok();
    Some((parse(1)?, parse(2)?))
}

/// `YYYY-MM` when `start..=end` is exactly one calendar month.
fn one_month(start: NaiveDate, end: NaiveDate) -> Option<String> {
    let first_of_next = if start.month() == 12 {
        NaiveDate::from_ymd_opt(start.year() + 1, 1, 1)?
    } else {
        NaiveDate::from_ymd_opt(start.year(), start.month() + 1, 1)?
    };
    (start.day() == 1 && end.succ_opt() == Some(first_of_next))
        .then(|| start.format("%Y-%m").to_string())
}

/// BAS-032 — heuristic fund suggestion for an unmapped label, in priority order:
/// first prefixed extraction (`CPAM`/`CAISSE` + digits matched against a fund's
/// `fund_identifier`), then a name-match fallback scored with a minimum of 3.
/// Both strategies are whitespace-insensitive (`CPAM 93` ≡ `CPAM93`), and a
/// fallback tie between two funds suppresses the suggestion — a wrong guess is
/// worse than none. Informational only (never pre-selected, BAS-033).
fn suggest_fund(label: &str, funds: &[Fund]) -> (Option<String>, Option<String>) {
    // Strategy 1: prefixed extraction — CPAM/CAISSE + digits → fund_identifier (BAS-032 §1)
    let cpam_re = regex::Regex::new(r"(?i)(?:CPAM|CAISSE)\s*(\d+)").ok();
    if let Some(re) = &cpam_re {
        if let Some(caps) = re.captures(label) {
            if let Some(num) = caps.get(1) {
                let identifier = num.as_str();
                if let Some(fund) = funds.iter().find(|f| f.fund_identifier == identifier) {
                    return (Some(fund.id.clone()), Some(fund.name.clone()));
                }
            }
        }
    }
    // Strategy 2: name-match fallback, min score 3 (BAS-032 §2)
    let label_upper = label.to_uppercase().replace(' ', "");
    let mut best_score = 0usize;
    let mut best_fund: Option<&Fund> = None;
    let mut ambiguous = false;
    for fund in funds {
        let fund_name_upper = fund.name.to_uppercase().replace(' ', "");
        let score = if label_upper.contains(&fund_name_upper) {
            fund_name_upper.len()
        } else if fund_name_upper.contains(&label_upper) {
            label_upper.len()
        } else {
            label_upper
                .chars()
                .zip(fund_name_upper.chars())
                .take_while(|(a, b)| a == b)
                .count()
        };
        if score < 3 {
            continue;
        }
        if score > best_score {
            best_score = score;
            best_fund = Some(fund);
            ambiguous = false;
        } else if score == best_score {
            ambiguous = true;
        }
    }
    match best_fund {
        Some(fund) if !ambiguous => (Some(fund.id.clone()), Some(fund.name.clone())),
        _ => (None, None),
    }
}

#[cfg(test)]
#[path = "reconciliation_tests.rs"]
mod tests;
