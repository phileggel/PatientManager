use std::collections::HashMap;
use std::sync::Arc;

use chrono::NaiveDate;

use crate::context::bank::{
    BankAccountService, BankEntryLinkRepository, BankEntryService, BankEntryType, BankError,
};
use crate::context::fund::{FundError, FundPaymentService, FundService};
use crate::context::procedure::ProcedureService;
use crate::shared::event_bus::{BankEntryUpdated, EventBus, ProcedureUpdated};
use crate::shared::logger::BACKEND;
use crate::shared::pdf_extractor;
use crate::shared::secure_path::{self, PathPolicy};

use super::bank_pdf_codec::BankStatementParseResult;
use super::error::{BankStatementReconciliationError, BankStatementReconciliationTask};
use super::label_mapping_repo::{BankFundLabelMapping, BankFundLabelMappingRepository};
use super::parser;
use super::reconciliation::FundAssignment;
use super::uow::{settle_group, GroupSettlementTransactionManager};

/// Maximum number of days between a fund payment group date and the bank
/// statement credit line date for AUTO-match: a group dated on D may appear on
/// the bank statement up to D+15 (BAS-051). Manual candidate search and
/// assignment are not date-bounded.
pub const MAX_DATE_OFFSET_DAYS: i64 = 15;

/// A confirmed match ready for bank transfer creation
#[derive(Debug, Clone)]
pub(crate) struct ConfirmedMatch {
    pub group_id: String,
    pub date: NaiveDate,
    pub amount: i64,
}

/// Orchestrator for bank statement reconciliation workflow
pub struct BankStatementOrchestrator {
    bank_account_service: Arc<BankAccountService>,
    fund_service: Arc<FundService>,
    fund_payment_service: Arc<FundPaymentService>,
    bank_transfer_service: Arc<BankEntryService>,
    transfer_link_repo: Arc<dyn BankEntryLinkRepository>,
    procedure_service: Arc<ProcedureService>,
    label_mapping_repo: Arc<dyn BankFundLabelMappingRepository>,
    event_bus: Arc<EventBus>,
    group_settlement: Arc<dyn GroupSettlementTransactionManager>,
}

impl BankStatementOrchestrator {
    #[allow(clippy::too_many_arguments, reason = "one argument per service")]
    pub fn new(
        bank_account_service: Arc<BankAccountService>,
        fund_service: Arc<FundService>,
        fund_payment_service: Arc<FundPaymentService>,
        bank_transfer_service: Arc<BankEntryService>,
        transfer_link_repo: Arc<dyn BankEntryLinkRepository>,
        procedure_service: Arc<ProcedureService>,
        label_mapping_repo: Arc<dyn BankFundLabelMappingRepository>,
        event_bus: Arc<EventBus>,
        group_settlement: Arc<dyn GroupSettlementTransactionManager>,
    ) -> Self {
        Self {
            bank_account_service,
            fund_service,
            fund_payment_service,
            bank_transfer_service,
            transfer_link_repo,
            procedure_service,
            label_mapping_repo,
            event_bus,
            group_settlement,
        }
    }

    /// Parse a bank statement PDF: validate the path, extract text, parse it
    /// into a structured `BankStatementParseResult`, then enforce R26 (the
    /// workflow halts with the `NO_VIR_SEPA_LINES` sentinel when no VIR SEPA
    /// credit lines remain). Synchronous — all underlying calls block.
    pub fn parse_bank_statement(
        &self,
        file_path: &str,
    ) -> Result<BankStatementParseResult, BankStatementReconciliationError> {
        let allowed_root =
            secure_path::user_home().ok_or(BankStatementReconciliationTask::HomeDirUnresolved)?;
        let canonical = secure_path::validate_user_path(
            file_path,
            &allowed_root,
            PathPolicy::ExistingFile {
                extensions: &["pdf"],
            },
        )
        .map_err(|e| {
            tracing::warn!(target: BACKEND, error = %e, "Bank statement path rejected by validator");
            BankStatementReconciliationTask::PathRejected
        })?;

        let text = pdf_extractor::extract_pdf_text(&canonical).map_err(|e| {
            tracing::error!(target: BACKEND, kind = %pdf_extractor::failure_kind(&e), "parse_bank_statement: PDF text extraction failed");
            BankStatementReconciliationTask::PdfExtractionFailed
        })?;
        tracing::info!(target: BACKEND, chars = text.len(), "PDF text extracted");

        let result = parser::parse_bank_statement(&text);
        let result = ensure_credit_lines(result)?;

        tracing::info!(
            target: BACKEND,
            credit_lines = result.credit_lines.len(),
            "Bank statement parsed successfully"
        );
        Ok(result)
    }

    /// Create BankTransfers for confirmed matches and update associated procedures.
    ///
    /// This method orchestrates the batch creation of bank transfers and procedure updates.
    /// Events are suppressed during processing and published once at the end for efficiency.
    ///
    /// For each confirmed match:
    /// 1. Create a bank transfer linked to the fund payment group
    /// 2. Update all procedures in the group to Payed status
    /// 3. Update confirmed_payment_date to the bank transfer date
    ///
    /// Internal helper reused by `validate_reconciliation` (BAS-093) to commit
    /// the per-group bank entries once the draft is recomputed server-side.
    async fn create_transfers(
        &self,
        bank_account_id: &str,
        confirmed_matches: Vec<ConfirmedMatch>,
    ) -> Result<u32, BankStatementReconciliationError> {
        let mut created_count = 0u32;

        for m in confirmed_matches {
            // Step 1: Create bank transfer (the orchestrator publishes once)
            let transfer = self
                .bank_transfer_service
                .create_transfer(
                    m.date.format("%Y-%m-%d").to_string(),
                    m.amount,
                    BankEntryType::FundWire,
                    bank_account_id.to_string(),
                )
                .await?;

            // Step 2: Link transfer to fund payment group
            self.transfer_link_repo
                .link_fund_groups(&transfer.id, std::slice::from_ref(&m.group_id))
                .await
                .map_err(|e| {
                    tracing::error!(target: BACKEND, err = ?e, "create_transfers: link_fund_groups failed");
                    BankError::DatabaseError
                })?;

            tracing::info!(
                target: BACKEND,
                group_id = %m.group_id,
                transfer_date = %m.date,
                "Bank transfer created"
            );

            // Step 3: Load the group's procedures and compute their paid state.
            let mut group = self
                .fund_payment_service
                .read_group(&m.group_id)
                .await?
                .ok_or_else(|| {
                    tracing::error!(
                        target: BACKEND,
                        group_id = %m.group_id,
                        "Fund payment group vanished while updating procedures for bank transfer"
                    );
                    BankStatementReconciliationTask::DatabaseError
                })?;

            let procedure_ids: Vec<String> =
                group.lines.iter().map(|l| l.procedure_id.clone()).collect();

            let procedures_to_update = self
                .procedure_service
                .read_procedures_by_ids(procedure_ids)
                .await
                .map_err(|e| {
                    tracing::error!(target: BACKEND, group_id = %m.group_id, error = %e, "Failed to read procedures for batch update");
                    BankStatementReconciliationTask::DatabaseError
                })?;

            let updated_procedures: Vec<_> = procedures_to_update
                .into_iter()
                .map(|procedure| procedure.settle_by_statement(m.date))
                .collect();

            // Step 4: Write the procedures and the group's BankPaid status in one
            // transaction (ADR-003). A failure leaves neither written and fails
            // the whole validate loudly: a group left unlocked after its
            // transfer exists would be re-matched by the next statement import
            // and get a duplicate transfer. ProcedureUpdated is published once
            // at the end; the group event goes out per group, as before.
            group.confirm_bank_payment()?;
            settle_group(
                self.group_settlement.as_ref(),
                updated_procedures,
                &m.group_id,
                group.status,
            )
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, group_id = %m.group_id, err = ?e, "Failed to settle group for bank transfer");
                BankStatementReconciliationTask::DatabaseError
            })?;
            self.fund_payment_service.notify_group_updated();

            tracing::info!(
                target: BACKEND,
                group_id = %m.group_id,
                procedure_count = group.lines.len(),
                transfer_date = %m.date,
                "Updated procedures to Payed status with bank transfer date (batch)"
            );

            created_count += 1;
        }

        // Publish events once after all transfers are created
        if created_count > 0 {
            let _ = self.event_bus.publish::<ProcedureUpdated>(ProcedureUpdated);
            let _ = self.event_bus.publish::<BankEntryUpdated>(BankEntryUpdated);
        }

        Ok(created_count)
    }

    /// Resolve IBAN to bank account
    pub async fn resolve_bank_account_from_iban(
        &self,
        iban: &str,
    ) -> Result<Option<crate::context::bank::BankAccount>, BankStatementReconciliationError> {
        Ok(self.bank_account_service.find_account_by_iban(iban).await?)
    }

    /// BAS-064 — compute the ephemeral bank-statement reconciliation as a pure
    /// function of the parsed statement plus the ordered correction list.
    ///
    /// Reads saved label mappings and live unsettled groups, applies the
    /// heuristic, runs the auto-match (BAS-050–054), then replays every
    /// correction in order (link-fund cascade BAS-066, group consumption
    /// BAS-067, multi-group balance BAS-090/091, remainder BAS-092).
    ///
    /// Read-only — no DB writes.
    pub async fn compute_reconciliation(
        &self,
        bank_account_id: &str,
        parse_result: &super::bank_pdf_codec::BankStatementParseResult,
        corrections: &[super::reconciliation::BankStatementCorrection],
    ) -> Result<super::reconciliation::BankStatementReconciliation, BankStatementReconciliationError>
    {
        let mappings = self.load_mappings(bank_account_id).await?;
        // service layer logs the error; propagate typed
        let groups = self.fund_payment_service.read_all_groups().await?;
        let funds = self.fund_service.read_all_funds().await?;
        // BAS-112 (D2) — one fund-scoped open-procedure read per known fund;
        // the engine filters per line, mirroring how funds/groups are supplied.
        let mut open_procedures = HashMap::new();
        for fund in &funds {
            let candidates = self
                .procedure_service
                .find_open_by_fund_with_patient(&fund.id)
                .await
                .map_err(|e| {
                    tracing::error!(target: BACKEND, err = ?e, "compute_reconciliation: find_open_by_fund_with_patient failed");
                    BankStatementReconciliationTask::DatabaseError
                })?;
            open_procedures.insert(fund.id.clone(), candidates);
        }
        let repos = super::reconciliation::BankStatementReconciliationRepos {
            mappings: &mappings,
            groups: &groups,
            funds: &funds,
            open_procedures: &open_procedures,
        };
        super::reconciliation::compute_reconciliation(parse_result, &repos, corrections)
    }

    /// BAS-063/035/070–073/093 — commit the reconciliation.
    ///
    /// Recomputes the reconciliation server-side from `corrections` (never trusts
    /// FE-supplied state), then in one pass:
    /// - Upserts label mappings implied by `LinkFund` corrections (BAS-035).
    /// - For every resolved (Matched/Rejected-exempt) line, creates N
    ///   `BankEntry` records — one per assigned group (BAS-093).
    /// - Moves each group's procedures to `FundPaid` / `PartiallyFundPaid`
    ///   (BAS-071) and locks the group to `BankPaid` (BAS-072–073).
    /// - Unresolved and needs-* lines are skipped (BAS-063).
    /// - Acknowledged remainders create nothing (BAS-092).
    ///
    /// Returns the count of `BankEntry` records created.
    pub async fn validate_reconciliation(
        &self,
        bank_account_id: &str,
        parse_result: &super::bank_pdf_codec::BankStatementParseResult,
        corrections: &[super::reconciliation::BankStatementCorrection],
    ) -> Result<u32, BankStatementReconciliationError> {
        use super::reconciliation::{BankStatementCorrection, BankStatementLineStatus};

        // BAS-063A — labels and entries go only to an account that exists: a deleted
        // one is gone, and its id answers `BankAccountNotFound` before anything is saved.
        self.bank_account_service
            .read_account(bank_account_id)
            .await?;

        // Recompute server-side — never trust FE-supplied reconciliation state (BAS-064).
        let reconciliation = self
            .compute_reconciliation(bank_account_id, parse_result, corrections)
            .await?;

        // BAS-035 — upsert the label mapping implied by each LinkFund correction.
        for correction in corrections {
            if let BankStatementCorrection::LinkFund {
                bank_label,
                assignment,
            } = correction
            {
                let fund_id = match assignment {
                    FundAssignment::Fund { fund_id } => fund_id.clone(),
                    FundAssignment::Rejected => "REJECTED".to_string(),
                };
                self.label_mapping_repo
                    .save_mapping(bank_account_id, bank_label, &fund_id)
                    .await
                    .map_err(|e| {
                        tracing::error!(target: BACKEND, err = ?e, "validate_reconciliation: save_mapping failed");
                        BankStatementReconciliationTask::DatabaseError
                    })?;
            }
        }

        // BAS-093 — one BankEntry per assigned group on every resolved (Matched)
        // line, each sized to its group's total amount (not the line amount).
        // Unresolved / needs-* lines are skipped (BAS-063); an acknowledged
        // remainder contributes no transfer (BAS-092).
        // service layer logs the error; propagate typed
        let groups = self.fund_payment_service.read_all_groups().await?;
        let mut confirmed_matches: Vec<ConfirmedMatch> = Vec::new();
        // Every date is read before the first group is created: a bad one creates none.
        let settled_lines = (reconciliation.lines.iter())
            .filter(|l| l.status == BankStatementLineStatus::Matched)
            .filter(|l| !l.assigned_group_ids.is_empty() || !l.assigned_procedure_ids.is_empty())
            .map(|l| {
                let date = NaiveDate::parse_from_str(&l.credit_line.date, "%Y-%m-%d");
                date.map(|date| (l, date))
            })
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| BankStatementReconciliationTask::InvalidConfirmedMatchDate)?;
        for (line, date) in settled_lines {
            for group_id in &line.assigned_group_ids {
                let amount = groups
                    .iter()
                    .find(|g| &g.id == group_id)
                    .map(|g| g.total_amount)
                    .ok_or_else(|| crate::context::fund::FundError::PaymentGroupNotFound {
                        fund_payment_group_id: group_id.clone(),
                    })?;
                confirmed_matches.push(ConfirmedMatch {
                    group_id: group_id.clone(),
                    date,
                    amount,
                });
            }

            // BAS-115 — a line resolved via procedures births its missing
            // FundPaymentGroup here (fund = line fund, payment date = bank
            // line date, total = Σ billed = covered_amount, one group line per
            // procedure), then settles it through the standard BAS-070–073
            // path below — write order: group first, then transfer + link,
            // then lock, procedures last. Created silent: the single
            // FundPaymentGroupUpdated per settled group comes from the
            // notify_group_updated call that follows the settle step.
            if !line.assigned_procedure_ids.is_empty() {
                // Engine invariant: an assignment requires a linked fund.
                let fund_id = line.fund_id.clone().ok_or_else(|| {
                    tracing::error!(target: BACKEND, line_id = %line.line_id, "validate_reconciliation: procedure-resolved line without a linked fund");
                    BankStatementReconciliationTask::ProcedureNotEligible
                })?;
                let born = self
                    .fund_payment_service
                    .create_group(
                        fund_id,
                        date,
                        line.covered_amount,
                        line.assigned_procedure_ids.clone(),
                        true,
                    )
                    .await?;
                confirmed_matches.push(ConfirmedMatch {
                    group_id: born.id,
                    date,
                    amount: born.total_amount,
                });
            }
        }

        self.create_transfers(bank_account_id, confirmed_matches)
            .await
    }

    /// BAS-041 — every saved label mapping, all accounts.
    pub async fn list_label_mappings(
        &self,
    ) -> Result<Vec<BankFundLabelMapping>, BankStatementReconciliationError> {
        self.label_mapping_repo.find_all_mappings().await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "list_label_mappings: find_all_mappings failed");
            BankStatementReconciliationTask::DatabaseError.into()
        })
    }

    /// BAS-042 — reassign a saved mapping to another fund or to rejected.
    /// An unknown fund is `FundNotFound`; a missing mapping is BAS-044.
    pub async fn reassign_label_mapping(
        &self,
        id: &str,
        assignment: FundAssignment,
    ) -> Result<BankFundLabelMapping, BankStatementReconciliationError> {
        let fund_id = match &assignment {
            FundAssignment::Fund { fund_id } => {
                if self.fund_service.read_fund(fund_id).await?.is_none() {
                    return Err(FundError::FundNotFound.into());
                }
                Some(fund_id.clone())
            }
            FundAssignment::Rejected => None,
        };
        self.label_mapping_repo
            .reassign_mapping(id, fund_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "reassign_label_mapping: reassign_mapping failed");
                BankStatementReconciliationError::from(BankStatementReconciliationTask::DatabaseError)
            })?
            .ok_or_else(|| BankStatementReconciliationTask::LabelMappingNotFound.into())
    }

    /// BAS-043 — delete a saved mapping; a missing one is BAS-044.
    pub async fn delete_label_mapping(
        &self,
        id: &str,
    ) -> Result<(), BankStatementReconciliationError> {
        let deleted = self.label_mapping_repo.delete_mapping(id).await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "delete_label_mapping: delete_mapping failed");
            BankStatementReconciliationError::from(BankStatementReconciliationTask::DatabaseError)
        })?;
        if deleted {
            Ok(())
        } else {
            Err(BankStatementReconciliationTask::LabelMappingNotFound.into())
        }
    }

    /// Load the saved label mappings for an account (BAS-035 read path).
    async fn load_mappings(
        &self,
        bank_account_id: &str,
    ) -> Result<
        Vec<super::label_mapping_repo::BankFundLabelMapping>,
        BankStatementReconciliationError,
    > {
        self.label_mapping_repo
            .find_mappings_for_account(bank_account_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "load_mappings: find_mappings_for_account failed");
                BankStatementReconciliationTask::DatabaseError.into()
            })
    }
}

/// R26 — Halt the workflow with the `NO_VIR_SEPA_LINES` sentinel when the
/// parsed statement contains no actionable VIR SEPA credit lines. The
/// frontend matches on this exact error string to display a dedicated
/// "no SEPA lines" guidance.
fn ensure_credit_lines(
    result: BankStatementParseResult,
) -> Result<BankStatementParseResult, BankStatementReconciliationError> {
    if result.credit_lines.is_empty() {
        tracing::warn!(target: BACKEND, "Bank statement parsed but contains no VIR SEPA credit lines");
        return Err(BankStatementReconciliationTask::NoSepaCreditLines.into());
    }
    Ok(result)
}

#[cfg(test)]
#[path = "orchestrator_tests.rs"]
mod tests;
