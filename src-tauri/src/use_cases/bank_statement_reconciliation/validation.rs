//! What a validate writes, prepared whole before a byte is written: the unit of work then
//! records all of it or nothing (BAS-074).

use std::collections::HashMap;

use chrono::NaiveDate;

use crate::context::bank::{BankAccount, BankEntry, BankEntryType};
use crate::context::fund::{FundError, FundPaymentGroup, FundPaymentGroupStatus};
use crate::context::procedure::Procedure;
use crate::shared::logger::BACKEND;

use super::corrections::{BankStatementCorrection, FundAssignment};
use super::error::{BankStatementReconciliationError, BankStatementReconciliationTask};
use super::reconciliation::{BankStatementLine, BankStatementLineStatus};

/// BAS-035 — what a label is linked to: a fund, or none when it is rejected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LabelAssignment {
    pub bank_label: String,
    pub fund_id: Option<String>,
}

/// BAS-070 to BAS-073 — one group settled by one bank entry.
pub(super) struct GroupSettlement {
    pub entry: BankEntry,
    pub group_id: String,
    pub status: FundPaymentGroupStatus,
    pub procedures: Vec<Procedure>,
}

/// Everything one validate writes.
pub(super) struct StatementValidation {
    pub bank_account_id: String,
    pub labels: Vec<LabelAssignment>,
    pub born_groups: Vec<FundPaymentGroup>,
    pub settlements: Vec<GroupSettlement>,
}

/// The groups the resolved lines settle, each with the date of its line.
#[derive(Debug, Default)]
pub(super) struct GroupsToSettle {
    pub dated: Vec<(FundPaymentGroup, NaiveDate)>,
    /// Those that do not exist yet (BAS-115), also in `dated`.
    pub born: Vec<FundPaymentGroup>,
}

impl GroupsToSettle {
    pub(super) fn procedure_ids(&self) -> Vec<String> {
        (self.dated.iter())
            .flat_map(|(group, _)| &group.lines)
            .map(|line| line.procedure_id.clone())
            .collect()
    }
}

/// BAS-035 — the label assignment each link correction implies, in their order.
pub(super) fn label_assignments(corrections: &[BankStatementCorrection]) -> Vec<LabelAssignment> {
    corrections
        .iter()
        .filter_map(|correction| match correction {
            BankStatementCorrection::LinkFund {
                bank_label,
                assignment,
            } => Some(LabelAssignment {
                bank_label: bank_label.clone(),
                fund_id: match assignment {
                    FundAssignment::Fund { fund_id } => Some(fund_id.clone()),
                    FundAssignment::Rejected => None,
                },
            }),
            _ => None,
        })
        .collect()
}

/// BAS-093, BAS-115 — the groups of every matched line: those assigned to it, or the one
/// born from its procedures. The other lines are skipped (BAS-063), and an acknowledged
/// remainder settles nothing (BAS-092).
pub(super) fn groups_to_settle(
    lines: &[BankStatementLine],
    groups: &[FundPaymentGroup],
) -> Result<GroupsToSettle, BankStatementReconciliationError> {
    let mut to_settle = GroupsToSettle::default();
    let settled_lines = (lines.iter())
        .filter(|l| l.status == BankStatementLineStatus::Matched)
        .filter(|l| !l.assigned_group_ids.is_empty() || !l.assigned_procedure_ids.is_empty());
    for line in settled_lines {
        let date = NaiveDate::parse_from_str(&line.credit_line.date, "%Y-%m-%d")
            .map_err(|_| BankStatementReconciliationTask::InvalidConfirmedMatchDate)?;
        for group_id in &line.assigned_group_ids {
            let group = groups.iter().find(|g| &g.id == group_id).ok_or_else(|| {
                FundError::PaymentGroupNotFound {
                    fund_payment_group_id: group_id.clone(),
                }
            })?;
            to_settle.dated.push((group.clone(), date));
        }
        if !line.assigned_procedure_ids.is_empty() {
            // Engine invariant: an assignment requires a linked fund.
            let fund_id = line.fund_id.clone().ok_or_else(|| {
                tracing::error!(target: BACKEND, line_id = %line.line_id, "groups_to_settle: procedure-resolved line without a linked fund");
                BankStatementReconciliationTask::ProcedureNotEligible
            })?;
            let born = FundPaymentGroup::new(
                fund_id,
                date,
                line.covered_amount,
                line.assigned_procedure_ids.clone(),
            )?;
            to_settle.born.push(born.clone());
            to_settle.dated.push((born, date));
        }
    }
    Ok(to_settle)
}

/// BAS-070 to BAS-073 — one bank entry per group, for the group's total, its procedures
/// paid on the line's date and the group settled. One missing from `procedures` refuses the
/// whole: its group is never settled without it.
pub(super) fn settlements(
    account: &BankAccount,
    groups: Vec<(FundPaymentGroup, NaiveDate)>,
    procedures: Vec<Procedure>,
) -> Result<Vec<GroupSettlement>, BankStatementReconciliationError> {
    let procedures: HashMap<String, Procedure> = procedures
        .into_iter()
        .map(|procedure| (procedure.id.clone(), procedure))
        .collect();
    groups
        .into_iter()
        .map(|(mut group, date)| {
            group.confirm_bank_payment()?;
            let settled = (group.lines.iter())
                .map(|line| {
                    let procedure = procedures.get(&line.procedure_id).ok_or_else(|| {
                        tracing::error!(target: BACKEND, group_id = %group.id, procedure_id = %line.procedure_id, "settlements: a procedure of the group is missing");
                        BankStatementReconciliationTask::DatabaseError
                    })?;
                    Ok(procedure.clone().settle_by_statement(date))
                })
                .collect::<Result<Vec<_>, BankStatementReconciliationError>>()?;
            Ok(GroupSettlement {
                entry: BankEntry::new(
                    date.to_string(),
                    group.total_amount,
                    BankEntryType::FundWire,
                    account.clone(),
                )?,
                procedures: settled,
                group_id: group.id,
                status: group.status,
            })
        })
        .collect()
}
