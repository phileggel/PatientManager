//! Types the core and the command adapters both use: they live in the core (B47).

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use specta::Type;

use super::split::SplitPart;
use crate::context::procedure::{ExpectedPaymentMethod, ProcedureStatus};

// `NormalizedPdfLine`, `PdfProcedureGroup`, `PdfDateRange` and `PdfParseResult` are the
// fund-PDF codec contract — moved to `fund_pdf_codec.rs` per IFC-060. This
// re-export preserves the existing import paths used by `service.rs`,
// `output/`, `data/`, `reconciliation/`, `parsing/pdf_parser.rs`, and the
// Specta-generated `parse_pdf_text` Tauri command.
pub use super::fund_pdf_codec::{
    NormalizedPdfLine, PdfDateRange, PdfParseResult, PdfProcedureGroup,
};

/// Type of detected anomaly
#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
pub enum AnomalyType {
    /// Fund in PDF differs from fund in database
    FundMismatch,
    /// Amount in PDF differs from amount in database
    AmountMismatch,
    /// Procedure date is off by 1 day (matched via date-1 pass)
    DateMismatch,
}

/// A single DB procedure match within an issue
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct DbMatch {
    pub procedure_id: String,
    #[specta(type = String)]
    pub procedure_date: NaiveDate,
    pub fund_id: Option<String>,
    pub amount: Option<i64>,
    pub anomalies: Vec<AnomalyType>,
}

/// A nearby unreconciled procedure candidate for manual linking
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct NotFoundCandidate {
    pub procedure_id: String,
    pub patient_name: String,
    pub ssn: String,
    #[specta(type = String)]
    pub procedure_date: NaiveDate,
    pub fund_id: Option<String>,
    pub expected_payment_method: ExpectedPaymentMethod,
    pub amount: i64,
    /// What it is billed beyond the line's amount; negative when less.
    pub gap: i64,
    /// What differs from the line (FPA-240A), the amount first.
    pub differences: Vec<AnomalyType>,
    /// Another patient than the procedure's holds the line's SSN (FPA-247).
    pub is_other_patients: bool,
}

/// The patient who holds the SSN of a line no procedure was found for (FPA-247).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct LineSsnHolder {
    /// `None` when their record has no name.
    pub name: Option<String>,
}

/// A procedure a negative line may take back (REF-251, REF-252), as its card
/// offers it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct LineRefundSource {
    pub procedure_id: String,
    pub patient_name: Option<String>,
    pub ssn: Option<String>,
    #[specta(type = String)]
    pub procedure_date: NaiveDate,
    /// REF-020, in thousandths of a euro.
    pub received_amount: i64,
    pub payment_status: ProcedureStatus,
    /// REF-252 — what it received beyond the line's amount; negative when less.
    pub gap: i64,
    /// FPA-244 — its patient holds an SSN other than the line's.
    pub has_other_ssn: bool,
}

/// The sources of a negative line, each list in its order; both empty for any
/// other line.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, Type)]
pub struct LineRefundSources {
    pub exact: Vec<LineRefundSource>,
    pub nearby: Vec<LineRefundSource>,
}

/// An unreconciled procedure for the post-reconciliation report
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct UnreconciledProcedure {
    pub procedure_id: String,
    pub patient_name: String,
    pub ssn: String,
    #[specta(type = String)]
    pub procedure_date: NaiveDate,
    pub amount: i64,
}

/// FPR-030, FPR-033 — the unreconciled procedures of a period, with their total.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct UnreconciledReport {
    pub procedures: Vec<UnreconciledProcedure>,
    pub total_amount: i64,
}

impl From<Vec<UnreconciledProcedure>> for UnreconciledReport {
    fn from(procedures: Vec<UnreconciledProcedure>) -> Self {
        Self {
            total_amount: procedures.iter().map(|p| p.amount).sum(),
            procedures,
        }
    }
}

/// A reconciliation match result (unified discriminated union for all scenarios)
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(tag = "type", content = "data")]
pub enum ReconciliationMatch {
    /// PDF line matched perfectly to one DB procedure (no anomalies)
    PerfectSingleMatch {
        pdf_line: NormalizedPdfLine,
        db_match: DbMatch,
    },
    /// PDF line matched perfectly to multiple DB procedures (no anomalies)
    PerfectGroupMatch {
        pdf_line: NormalizedPdfLine,
        db_matches: Vec<DbMatch>,
    },
    /// PDF line matched to one DB procedure with anomalies
    SingleMatchIssue {
        pdf_line: NormalizedPdfLine,
        db_match: DbMatch,
    },
    /// PDF line matched to multiple DB procedures with anomalies
    GroupMatchIssue {
        pdf_line: NormalizedPdfLine,
        db_matches: Vec<DbMatch>,
    },
    /// Too many procedures found for a single PDF line (above threshold, unresolvable)
    TooManyMatchIssue {
        pdf_line: NormalizedPdfLine,
        candidate_ids: Vec<String>,
    },
    /// PDF line not found in database; nearby_candidates are unreconciled procedures within ±1 day,
    /// none for a negative line, which is offered its refund_sources instead (FPA-161)
    NotFoundIssue {
        pdf_line: NormalizedPdfLine,
        nearby_candidates: Vec<NotFoundCandidate>,
        refund_sources: LineRefundSources,
        /// `None` when no record holds the line's SSN.
        ssn_holder: Option<LineSsnHolder>,
    },
}

impl ReconciliationMatch {
    /// True when this match represents an anomaly requiring user attention
    /// (any `*Issue` variant). Perfect matches return `false`.
    pub fn is_issue(&self) -> bool {
        matches!(
            self,
            ReconciliationMatch::SingleMatchIssue { .. }
                | ReconciliationMatch::GroupMatchIssue { .. }
                | ReconciliationMatch::TooManyMatchIssue { .. }
                | ReconciliationMatch::NotFoundIssue { .. }
        )
    }
}

/// Complete reconciliation result structured as unified matches
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct ReconciliationResult {
    /// Unified array of all reconciliation matches (perfect + issues)
    pub matches: Vec<ReconciliationMatch>,
}

impl ReconciliationResult {
    /// Count of matches that represent an anomaly (any `*Issue` variant).
    pub fn issue_count(&self) -> usize {
        self.matches.iter().filter(|m| m.is_issue()).count()
    }

    /// How many issues no correction resolves (PDM-061): they block the validation.
    pub(crate) fn blocking_issue_count(&self) -> usize {
        self.matches
            .iter()
            .filter(|m| matches!(m, ReconciliationMatch::TooManyMatchIssue { .. }))
            .count()
    }
}

// ============ Fund Payment Reconciliation DTOs ============

/// Fund payment group candidate created from PDF reconciliation data
/// One per group of the statement, two of the same fund and date included (FPA-022)
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct FundPaymentGroupCandidate {
    /// Fund identifier from PDF (e.g., "CPAM n° 931")
    pub fund_label: String,
    /// Payment date (serialized as ISO string YYYY-MM-DD for frontend)
    #[specta(type = String)]
    pub payment_date: NaiveDate,
    /// Total amount stated in PDF for this group
    pub total_amount: i64,
    /// Sum of matched procedure amounts
    pub matched_amount: i64,
    /// Coverage status: is matched_amount == total_amount?
    pub is_fully_covered: bool,
    /// The lines of the statement this payment pays
    pub lines: Vec<CandidateLine>,
    /// Recorded payments with this fund, date and total that already stood for other
    /// groups when the statement was read (FPA-061)
    pub recorded_for_others: Vec<String>,
}

impl FundPaymentGroupCandidate {
    /// The procedures of its lines, in the lines' order.
    pub fn procedure_ids(&self) -> impl Iterator<Item = &String> {
        self.lines.iter().flat_map(|line| &line.procedure_ids)
    }
}

/// A line a payment pays: what its procedures are judged on (FPA-301, FPA-302).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct CandidateLine {
    /// Its index in the statement
    pub line_index: u32,
    #[specta(type = String)]
    pub procedure_start_date: NaiveDate,
    /// The start date again for a line with one date
    #[specta(type = String)]
    pub procedure_end_date: NaiveDate,
    /// Amount in thousandths of a euro
    pub amount: i64,
    /// The procedures the matching gave it
    pub procedure_ids: Vec<String>,
}

/// A group of the PDF the import leaves out because its stated total is not
/// positive: the fund takes money back (FPA-070). It is named to the user, who
/// records it by hand; nothing of it is matched or created.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct LeftOutPdfGroup {
    /// Fund label as the PDF states it
    pub fund_label: String,
    #[specta(type = String)]
    pub payment_date: NaiveDate,
    /// Total stated in the PDF (thousandths of a euro), zero or negative
    pub total_amount: i64,
}

/// A group of the PDF that could not be read (FPA-073): the fund and the patient of a line
/// could not be told apart, or its lines have several funds. It is named to the user, who
/// enters it by hand; nothing of it is matched or created.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct UnreadPdfGroup {
    /// The total line's fund name
    pub fund_label: String,
    #[specta(type = String)]
    pub payment_date: NaiveDate,
    /// Total stated in the PDF (thousandths of a euro)
    pub total_amount: i64,
}

/// A group of the PDF already imported: a recorded fund-payment group has its fund,
/// payment date and total (FPA-050). It is named to the user; none of its lines is
/// matched (FPA-051).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct AlreadyImportedPdfGroup {
    /// Fund label as the PDF states it
    pub fund_label: String,
    #[specta(type = String)]
    pub payment_date: NaiveDate,
    /// Total stated in the PDF (thousandths of a euro)
    pub total_amount: i64,
}

/// The payments of a statement, and what they come to.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct StatementRecap {
    pub procedure_count: u32,
    /// Thousandths of a euro
    pub total_amount: i64,
    /// One per payment to record, in the order of the PDF.
    pub payments: Vec<StatementPayment>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct StatementPayment {
    pub fund_label: String,
    #[specta(type = String)]
    pub payment_date: NaiveDate,
    pub procedure_count: u32,
    /// Total stated in the PDF (thousandths of a euro)
    pub total_amount: i64,
}

/// Response from PDF reconciliation workflow
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct ReconcileAndCandidatesResponse {
    /// Grouped payment candidates ready for user validation
    pub candidates: Vec<FundPaymentGroupCandidate>,
    /// What these candidates come to, for a statement with no issue.
    pub recap: StatementRecap,
    /// Raw reconciliation details for reference
    pub reconciliation: ReconciliationResult,
    /// How many issues wait for the user, the blocking ones included.
    pub issue_count: u32,
    /// How many of them no correction resolves (PDM-061).
    pub blocking_issue_count: u32,
    /// The dates of the unreconciled-procedures report (FPA-500).
    pub pdf_date_range: Option<PdfDateRange>,
    /// `true` when every group left to reconcile is already imported (FPA-058), and every
    /// group and line could be read (FPA-054): the frontend shows
    /// an "already imported" empty state, with nothing to validate.
    pub already_imported: bool,
    /// Groups already imported (FPA-051), in the order of the PDF.
    pub already_imported_groups: Vec<AlreadyImportedPdfGroup>,
    /// Groups left out of the import (FPA-070), in the order of the PDF (FPA-078).
    pub left_out_groups: Vec<LeftOutPdfGroup>,
    /// Groups that could not be read (FPA-074), in the order of the PDF.
    pub unread_groups: Vec<UnreadPdfGroup>,
}

/// Auto-correction action for an anomaly
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub enum AutoCorrection {
    /// Update procedure amount to PDF amount
    AmountMismatch {
        procedure_id: String,
        pdf_amount: i64,
    },
    /// Update procedure fund to PDF fund
    FundMismatch {
        procedure_id: String,
        pdf_fund_label: String,
    },
    /// Update procedure date to PDF date
    DateMismatch {
        procedure_id: String,
        #[specta(type = String)]
        pdf_date: NaiveDate,
    },
    /// Create new procedure from PDF line (creates patient if not found)
    CreateProcedure {
        line_index: u32,
        ssn: String,
        patient_name: String,
        #[specta(type = String)]
        procedure_date: NaiveDate,
        billed_amount: i64,
        pdf_fund_label: String,
    },
    /// Split one PDF line into several procedures, one per part (FPA-255 to
    /// FPA-258); the patient, fund and payment date are the line's.
    SplitIntoProcedures {
        line: NormalizedPdfLine,
        parts: Vec<SplitPart>,
    },
    /// Link existing procedure to fund payment and correct patient SSN from PDF
    LinkProcedure {
        /// The line's place in the statement (FPA-246).
        line_index: u32,
        procedure_id: String,
        pdf_ssn: String,
        pdf_fund_label: String,
        /// The line's amount, which the procedure must have in the end (FPA-240B).
        pdf_amount: i64,
        #[specta(type = String)]
        payment_date: NaiveDate,
    },
    /// Create the procedure of a negative line and make it the linked refund of
    /// the procedure it takes back (FPA-241)
    LinkRefund {
        line: NormalizedPdfLine,
        source_procedure_id: String,
    },
    /// Dispute the fund payment amount: keep billed_amount unchanged,
    /// set paid_amount to the PDF amount (what the fund claims to have paid).
    /// Sets payment_status to PartiallyReconciled.
    DisputeAmount {
        procedure_id: String,
        /// Amount actually paid by the fund (from PDF), in thousandths of a euro
        paid_amount: i64,
    },
}

/// What the user chose for an amount below the billed one (FPA-304).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
pub enum AmountChoice {
    Corrected,
    Disputed,
}

/// What a line is given to one of its procedures, as the card sent it (FPA-304).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct DistributionShare {
    pub procedure_id: String,
    /// In thousandths of a euro
    pub amount: i64,
    pub choice: Option<AmountChoice>,
}

/// Request to create fund payment groups with auto-corrections
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct CreateFundPaymentWithAutoCorrectionsRequest {
    /// Validated candidates to process
    pub candidates: Vec<FundPaymentGroupCandidate>,
    /// Auto-corrections to apply
    pub auto_corrections: Vec<AutoCorrection>,
}

#[cfg(test)]
#[path = "dto_tests.rs"]
mod tests;
