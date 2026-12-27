use std::collections::HashMap;
use std::sync::Arc;

use crate::context::bank::{BankAccountService, BankEntryLinkRepository, BankEntryService};
use crate::context::fund::{FundError, FundPaymentGroup, FundPaymentService, FundService};
use crate::context::procedure::ProcedureService;
use crate::shared::logger::BACKEND;
use crate::shared::pdf_extractor;
use crate::shared::secure_path::{self, PathPolicy};

use super::bank_pdf_codec::BankStatementParseResult;
use super::corrections::{BankStatementCorrection, FundAssignment};
use super::cover::{ChosenItems, LineCover};
use super::error::{BankStatementReconciliationError, BankStatementReconciliationTask};
use super::parser;
use super::recorded_lines::{wires_of, RecordedWire};
use super::uow::{self, StatementValidationTransactionManager};
use super::validation::{self, StatementValidation};
use crate::shared::import_memory::{BankFundLabelMapping, BankFundLabelMappingRepository};

/// Maximum number of days between a fund payment group date and the bank
/// statement credit line date for AUTO-match: a group dated on D may appear on
/// the bank statement up to D+15 (BAS-051). Manual candidate search and
/// assignment are not date-bounded.
pub const MAX_DATE_OFFSET_DAYS: i64 = 15;

/// Orchestrator for bank statement reconciliation workflow
pub struct BankStatementOrchestrator {
    bank_account_service: Arc<BankAccountService>,
    fund_service: Arc<FundService>,
    fund_payment_service: Arc<FundPaymentService>,
    bank_entry_service: Arc<BankEntryService>,
    procedure_service: Arc<ProcedureService>,
    label_mapping_repo: Arc<dyn BankFundLabelMappingRepository>,
    bank_links: Arc<dyn BankEntryLinkRepository>,
    validation_writes: Arc<dyn StatementValidationTransactionManager>,
}

impl BankStatementOrchestrator {
    #[allow(clippy::too_many_arguments, reason = "one argument per service")]
    pub fn new(
        bank_account_service: Arc<BankAccountService>,
        fund_service: Arc<FundService>,
        fund_payment_service: Arc<FundPaymentService>,
        bank_entry_service: Arc<BankEntryService>,
        procedure_service: Arc<ProcedureService>,
        label_mapping_repo: Arc<dyn BankFundLabelMappingRepository>,
        bank_links: Arc<dyn BankEntryLinkRepository>,
        validation_writes: Arc<dyn StatementValidationTransactionManager>,
    ) -> Self {
        Self {
            bank_account_service,
            fund_service,
            fund_payment_service,
            bank_entry_service,
            procedure_service,
            label_mapping_repo,
            bank_links,
            validation_writes,
        }
    }

    /// Parse a bank statement PDF: validate the path, extract text, parse it
    /// into a structured `BankStatementParseResult`, then enforce R26 (the
    /// workflow halts with the `NO_VIR_SEPA_LINES` sentinel when no VIR SEPA
    /// credit lines remain).
    pub async fn parse_bank_statement(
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

        let text = pdf_extractor::read_apart(&canonical, |pdf| pdf_extractor::extract_pdf_text(pdf)).await.map_err(|e| {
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

    /// BAS-074 — write a whole validation, then tell the listeners. A failure leaves nothing
    /// written and raises no event.
    async fn record(
        &self,
        validation: StatementValidation,
    ) -> Result<(), BankStatementReconciliationError> {
        let settles = !validation.settlements.is_empty();
        uow::record(self.validation_writes.as_ref(), validation)
            .await
            .map_err(|e| match e.downcast::<BankStatementReconciliationTask>() {
                Ok(refusal) => refusal,
                Err(e) => {
                    tracing::error!(target: BACKEND, err = ?e, "validate_reconciliation: unit of work failed");
                    BankStatementReconciliationTask::DatabaseError
                }
            })?;
        if settles {
            self.fund_payment_service.notify_group_updated();
            self.procedure_service.notify_procedures_updated();
            self.bank_entry_service.notify_transfers_updated();
        }
        Ok(())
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
        corrections: &[BankStatementCorrection],
    ) -> Result<super::reconciliation::BankStatementReconciliation, BankStatementReconciliationError>
    {
        // service layer logs the error; propagate typed
        let groups = self.fund_payment_service.read_all_groups().await?;
        self.compute_with(bank_account_id, parse_result, corrections, &groups)
            .await
    }

    /// [`Self::compute_reconciliation`] on groups already read.
    async fn compute_with(
        &self,
        bank_account_id: &str,
        parse_result: &super::bank_pdf_codec::BankStatementParseResult,
        corrections: &[BankStatementCorrection],
        groups: &[FundPaymentGroup],
    ) -> Result<super::reconciliation::BankStatementReconciliation, BankStatementReconciliationError>
    {
        let mappings = self.load_mappings(bank_account_id).await?;
        let funds = self.fund_service.read_all_funds().await?;
        let wires = self.load_wires(bank_account_id, groups).await?;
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
            groups,
            funds: &funds,
            open_procedures: &open_procedures,
            wires: &wires,
        };
        super::reconciliation::compute_reconciliation(parse_result, &repos, corrections)
    }

    /// BAS-063/035/070–074/093 — commit the reconciliation.
    ///
    /// Recomputes it server-side from `corrections` (never trusts FE-supplied state),
    /// prepares all it writes (`validation`), then records everything or nothing (BAS-074).
    ///
    /// Returns the count of `BankEntry` records created.
    pub async fn validate_reconciliation(
        &self,
        bank_account_id: &str,
        parse_result: &super::bank_pdf_codec::BankStatementParseResult,
        corrections: &[BankStatementCorrection],
    ) -> Result<u32, BankStatementReconciliationError> {
        // BAS-063A — labels and entries go only to an account that exists: a deleted
        // one is gone, and its id answers `BankAccountNotFound` before anything is saved.
        let account = self
            .bank_account_service
            .read_account(bank_account_id)
            .await?;

        // Read once: a group settled after this is refused at its link (BAS-053C).
        let groups = self.fund_payment_service.read_all_groups().await?;
        // Recompute server-side — never trust FE-supplied reconciliation state (BAS-064).
        let reconciliation = self
            .compute_with(bank_account_id, parse_result, corrections, &groups)
            .await?;
        let to_settle = validation::groups_to_settle(&reconciliation.lines, &groups)?;
        let procedures = self
            .procedure_service
            .read_procedures_by_ids(to_settle.procedure_ids())
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, error = %e, "validate_reconciliation: read_procedures_by_ids failed");
                BankStatementReconciliationTask::DatabaseError
            })?;
        let settlements = validation::settlements(&account, to_settle.dated, procedures)?;
        let entry_count = settlements.len();

        self.record(StatementValidation {
            bank_account_id: bank_account_id.to_string(),
            labels: validation::label_assignments(corrections),
            born_groups: to_settle.born,
            settlements,
        })
        .await?;

        tracing::info!(target: BACKEND, entry_count, "Bank statement validated");
        Ok(u32::try_from(entry_count).unwrap_or(u32::MAX))
    }

    /// BAS-091 — what the chosen items would cover of a line, nothing written. An item that
    /// does not exist covers nothing; the assignment is judged when made (BAS-094).
    pub async fn line_cover(
        &self,
        line_amount: i64,
        chosen: ChosenItems,
    ) -> Result<LineCover, BankStatementReconciliationError> {
        let amounts: Vec<i64> = match chosen {
            ChosenItems::Groups { group_ids } => {
                let groups = self.fund_payment_service.read_all_groups().await?;
                (groups.iter())
                    .filter(|group| group_ids.contains(&group.id))
                    .map(|group| group.total_amount)
                    .collect()
            }
            ChosenItems::Procedures { procedure_ids } => {
                let procedures = (self.procedure_service.read_procedures_by_ids(procedure_ids))
                    .await
                    .map_err(|e| {
                        tracing::error!(target: BACKEND, error = %e, "line_cover: read_procedures_by_ids failed");
                        BankStatementReconciliationTask::DatabaseError
                    })?;
                procedures.iter().map(|p| p.billed_amount).collect()
            }
        };
        Ok(LineCover::of(line_amount, &amounts))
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

    /// BAS-055 — the funds' wires the account holds, read at each draft (BAS-055D).
    async fn load_wires(
        &self,
        bank_account_id: &str,
        groups: &[FundPaymentGroup],
    ) -> Result<Vec<RecordedWire>, BankStatementReconciliationError> {
        let entries = self.bank_entry_service.read_all_transfers().await?;
        let group_ids: Vec<String> = groups.iter().map(|group| group.id.clone()).collect();
        let entry_of_group = (self.bank_links)
            .find_entries_of_fund_groups(&group_ids)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "load_wires: find_entries_of_fund_groups failed");
                BankStatementReconciliationTask::DatabaseError
            })?;
        Ok(wires_of(bank_account_id, entries, &entry_of_group, groups))
    }

    /// Load the saved label mappings for an account (BAS-035 read path).
    async fn load_mappings(
        &self,
        bank_account_id: &str,
    ) -> Result<Vec<BankFundLabelMapping>, BankStatementReconciliationError> {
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
