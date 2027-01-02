use chrono::NaiveDate;

use super::expected_payment::ExpectedPaymentMethod;
use super::procedure::Procedure;
use super::procedure_status::{PaymentMethod, ProcedureStatus};

/// Domain projection: a procedure pending reconciliation, enriched with patient identity data.
pub struct UnreconciledProcedure {
    pub procedure_id: String,
    pub patient_name: Option<String>,
    pub patient_ssn: Option<String>,
    pub procedure_date: NaiveDate,
    pub fund_id: Option<String>,
    pub amount: Option<i64>,
    /// PRO-340 — its awaited amount was written off: the FPA-500 report
    /// leaves it out, FPA-161's candidates keep it (PRO-342A).
    pub written_off: bool,
    /// FPA-500 leaves out the one no fund is to pay, FPA-161 gives it with this method.
    pub expected_payment_method: ExpectedPaymentMethod,
}

impl UnreconciledProcedure {
    /// FPA-500 — whether the report names it: a fund is to pay it, and its awaited amount
    /// was not written off (PRO-340).
    pub(crate) fn is_reported(&self) -> bool {
        !self.written_off && self.expected_payment_method.is_fund()
    }
}

/// Domain projection: an *open* procedure (BAS-112) — `Created`, to be paid by
/// its fund, positive billed amount, in no active fund-payment-group line — enriched with the
/// patient display name for the bank-reconciliation candidate list.
#[derive(Debug, Clone)]
pub struct OpenProcedureCandidate {
    pub procedure_id: String,
    pub procedure_date: NaiveDate,
    pub billed_amount: i64,
    pub patient_name: Option<String>,
}

#[cfg_attr(test, mockall::automock)]
#[async_trait::async_trait]
pub trait ProcedureRepository: Send + Sync {
    #[allow(clippy::too_many_arguments, reason = "one argument per field")]
    async fn create_procedure(
        &self,
        patient_id: String,
        fund_id: Option<String>,
        procedure_type_id: String,
        procedure_date: NaiveDate,
        billed_amount: i64,
        payment_method: PaymentMethod,
        fund_reconciliation_date: Option<NaiveDate>,
        confirmed_payment_date: Option<NaiveDate>,
        paid_amount: Option<i64>,
        payment_status: ProcedureStatus,
    ) -> anyhow::Result<Procedure>;

    async fn read_all_procedures(&self) -> anyhow::Result<Vec<Procedure>>;
    async fn read_procedure(&self, id: &str) -> anyhow::Result<Option<Procedure>>;
    async fn read_procedures_by_ids(&self, ids: &[String]) -> anyhow::Result<Vec<Procedure>>;
    async fn read_procedures_by_patient_id(
        &self,
        patient_id: &str,
    ) -> anyhow::Result<Vec<Procedure>>;
    /// The procedures of these patients in one query (BE-28), in the order they were recorded.
    async fn read_procedures_by_patient_ids(
        &self,
        patient_ids: &[String],
    ) -> anyhow::Result<Vec<Procedure>>;
    async fn update_procedure(&self, procedure: Procedure) -> anyhow::Result<Procedure>;
    /// PRO-030 — false when a payment record still refers to it, or no row matched.
    async fn delete_procedure(&self, id: &str) -> anyhow::Result<bool>;

    /// FPA-010 — the `Created` procedures of the patients holding these SSNs, dated in the
    /// range and that a fund is to pay (FPA-101), each with its patient's SSN: those a
    /// statement's lines may take.
    async fn find_procedures_by_ssns_and_date_range_with_ssn(
        &self,
        ssns: &[String],
        start_date: NaiveDate,
        end_date: NaiveDate,
    ) -> anyhow::Result<Vec<(String, Procedure)>>;

    /// FPM-100 — the fund's `Created` procedures it is to pay, the latest first, whatever holds
    /// them.
    async fn find_created_by_fund(&self, fund_id: &str) -> anyhow::Result<Vec<Procedure>>;

    /// PRO-340, PRO-341 — stores the procedure's write-off as it stands, and
    /// nothing else of it; `false` when no procedure has its id.
    async fn update_write_off(&self, procedure: &Procedure) -> anyhow::Result<bool>;

    /// PRO-344 — the written-off procedures, whatever their date, in PRO-170's
    /// order.
    async fn find_written_off(&self) -> anyhow::Result<Vec<Procedure>>;

    /// The `Created` procedures of a period in no fund payment line, whatever their billed
    /// amount, by procedure date.
    async fn find_unreconciled_by_date_range(
        &self,
        start_date: NaiveDate,
        end_date: NaiveDate,
    ) -> anyhow::Result<Vec<UnreconciledProcedure>>;

    /// The procedures of these months (YYYY-MM) that prevent their re-import: a blocking
    /// status (`ProcedureStatus::is_blocking`, EXI-160), a fund payment line, a bank entry or a
    /// procedure refund that names it (EXI-161), or a write-off (EXI-162).
    async fn find_blocking_in_months(&self, months: &[String]) -> anyhow::Result<Vec<Procedure>>;

    /// Find procedures eligible for a direct bank payment (CHECK/CREDIT_CARD/CASH).
    /// Returns procedures with status CREATED and procedure_date in [date_min, date_max].
    /// Used for the 7-day window selection (R14) and expanded search (R20).
    async fn find_created_in_date_range(
        &self,
        date_min: NaiveDate,
        date_max: NaiveDate,
    ) -> anyhow::Result<Vec<Procedure>>;

    /// Find the Created procedures a given fund is to pay (FPM-100) with procedure_date <= date (R19).
    /// Used by the edit modal to populate the "add procedures" selector.
    async fn find_created_by_fund_before_date(
        &self,
        fund_id: &str,
        date: NaiveDate,
    ) -> anyhow::Result<Vec<Procedure>>;

    /// Find the fund's open procedures (BAS-112) with the patient display name,
    /// ordered oldest `procedure_date` first, id ascending as the tiebreak.
    async fn find_open_by_fund_with_patient(
        &self,
        fund_id: &str,
    ) -> anyhow::Result<Vec<OpenProcedureCandidate>>;
}
