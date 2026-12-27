//! Reconciliation model and recompute engine for the unified bank reconciliation
//! list (BAS-060–069, BAS-090–094).
//!
//! `compute_reconciliation` is the sole entry point: it is a pure read-only function
//! that derives the full `BankStatementReconciliation` from the parsed statement plus
//! an ordered list of user corrections, without writing anything to the
//! database.

use std::collections::{HashMap, HashSet};

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::context::fund::{Fund, FundPaymentGroup};
use crate::context::procedure::OpenProcedureCandidate;
use crate::shared::import_memory::BankFundLabelMapping;
use crate::use_cases::bank_statement_reconciliation::{
    bank_pdf_codec::{BankStatementCreditLine, BankStatementParseResult},
    corrections::{self, BankStatementCorrection},
    cover::{CoverExtent, LineCover},
    error::BankStatementReconciliationError,
    fund_suggestion::suggest_fund,
    label_rows::{label_rows, LabelRow},
    orchestrator::MAX_DATE_OFFSET_DAYS,
    recap::{build_recap, BankStatementRecap},
    recorded_lines::{recorded_lines, RecordedWire},
};

// =============================================================================
// Wire types (BAS-060–102)
// =============================================================================

/// The recomputed reconciliation state: every statement line with its status
/// (BAS-061), candidate proposals, the labels, and the recap.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct BankStatementReconciliation {
    /// All lines in document order (BAS-060).
    pub lines: Vec<BankStatementLine>,
    /// One row per label, for the step that links them: a view of the lines (#428).
    pub label_rows: Vec<LabelRow>,
    /// The recap the screen shows before validate: a view of the lines, no
    /// business rule of its own (owner, 2026-11-15).
    pub recap: BankStatementRecap,
    /// BAS-055C — how many lines are already recorded, and set aside.
    pub recorded_line_count: u32,
    /// BAS-055F — the statement brings nothing new: the screen says so in place of the steps.
    pub already_imported: bool,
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

/// BAS-061 — the per-line statuses.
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
    /// Its transfer is recorded already, whatever its label (BAS-055, BAS-055A).
    AlreadyRecorded,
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
    /// The funds' wires the account holds (BAS-055).
    pub wires: &'a [RecordedWire],
}

// =============================================================================
// compute_reconciliation
// =============================================================================

/// Internal working state for one line while the corrections are replayed.
pub(super) struct WorkingLine {
    pub line_id: String,
    pub credit_line: BankStatementCreditLine,
    /// Some(fund_id) when linked to a fund, None when not yet linked.
    pub fund_id: Option<String>,
    /// BAS-055C — its transfer is recorded already: no match and no correction reaches it.
    pub recorded: bool,
    /// True when the label was explicitly rejected (BAS-030).
    pub rejected: bool,
    pub assigned_group_ids: Vec<String>,
    pub assigned_procedure_ids: Vec<String>,
    /// True while an assignment correction, even an empty one, applies to this line:
    /// it takes precedence over the auto-match (BAS-062A).
    pub auto_match_overridden: bool,
    pub remainder_acknowledged: bool,
    /// Parsed credit-line date (None when the date string is malformed).
    pub line_date: Option<NaiveDate>,
    pub suggested_fund_id: Option<String>,
    pub suggested_fund_name: Option<String>,
}

/// A line as the saved mappings leave it, before any match (BAS-061).
fn seed_line(
    idx: usize,
    cl: &BankStatementCreditLine,
    recorded: bool,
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
        recorded,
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
    let recorded = recorded_lines(
        &parse_result.credit_lines,
        parse_result.unparsed_count,
        repos.mappings,
        repos.wires,
    );
    let mut lines: Vec<WorkingLine> = parse_result
        .credit_lines
        .iter()
        .zip(&recorded.flags)
        .enumerate()
        .map(|(idx, (line, recorded))| seed_line(idx, line, *recorded, repos))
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
    corrections::replay(
        corrections,
        &mut lines,
        repos,
        &mut consumed,
        &mut consumed_procedures,
    )?;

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

    let recap = build_recap(&reconciliation_lines, parse_result.period.as_deref());
    Ok(BankStatementReconciliation {
        label_rows: label_rows(&reconciliation_lines),
        lines: reconciliation_lines,
        recap,
        recorded_line_count: recorded.flags.iter().filter(|recorded| **recorded).count() as u32,
        already_imported: recorded.already_imported,
    })
}

/// BAS-050–054 — auto-match resolved (fund-known, not rejected, unassigned)
/// lines against eligible unsettled groups. Exact fund + exact amount + date
/// tolerance, exclusive (a matched line and group are both locked).
///
/// Offsets are scanned nearest-first (exact-day outward to the tolerance
/// edge) so a group settles the line closest to its date; within one offset
/// pass, lines are processed oldest-first (BAS-052).
pub(super) fn auto_match(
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
                && !l.recorded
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
    let item_amounts: Vec<i64> = wl
        .assigned_group_ids
        .iter()
        .filter_map(|gid| groups.iter().find(|g| &g.id == gid))
        .map(|g| g.total_amount)
        .chain(
            wl.assigned_procedure_ids
                .iter()
                .filter_map(|pid| procedure_pool.iter().find(|c| &c.procedure_id == pid))
                .map(|c| c.billed_amount),
        )
        .collect();
    let cover = LineCover::of(line_amount, &item_amounts);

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
    let mut candidate_groups =
        candidate_groups(wl, groups, funds, &consumed_by_others, line_amount);
    // BAS-112 — the linked fund's open procedures, repo order preserved
    // (oldest first, id tiebreak); minus those consumed by OTHER lines. Not
    // ceiling-filtered: the billed amount is what it is, and the exact flag +
    // overflow guard carry the amount semantics (BAS-117 accepted dead-end).
    let mut candidate_procedures: Vec<BankStatementProcedureCandidate> = procedure_pool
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

    if wl.recorded {
        // BAS-055C — nothing is offered for a line set aside.
        candidate_groups.clear();
        candidate_procedures.clear();
    }

    let has_assignment = !wl.assigned_group_ids.is_empty() || !wl.assigned_procedure_ids.is_empty();
    let status = if wl.recorded {
        BankStatementLineStatus::AlreadyRecorded
    } else if wl.rejected {
        BankStatementLineStatus::Rejected
    } else if wl.fund_id.is_none() {
        BankStatementLineStatus::NeedsLink
    } else if has_assignment {
        if cover.extent == CoverExtent::Exact || wl.remainder_acknowledged {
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
        covered_amount: cover.covered_amount,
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

#[cfg(test)]
#[path = "reconciliation_tests.rs"]
pub(super) mod tests;
