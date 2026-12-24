//! What a negative line may take back, offered on its card (FPA-160, FPA-244).

use crate::context::procedure::{NegativeLine, PaidProcedure, RefundSources};

use super::data::FundCache;
use super::dto::{LineRefundSource, LineRefundSources, NormalizedPdfLine};
use super::error::FundPaymentReconciliationError;
use super::service::{db_error, ReconciliationService};

impl ReconciliationService {
    /// REF-251, REF-252 — the sources of a negative line, whose patient is the one
    /// with its SSN. A read that fails is an error: no source to offer reads as
    /// "nothing matches".
    pub(super) async fn refund_sources(
        &self,
        line: &NormalizedPdfLine,
        funds: &FundCache,
    ) -> Result<LineRefundSources, FundPaymentReconciliationError> {
        let patient = self
            .patient_repository
            .find_patient_by_ssn(&line.ssn)
            .await
            .map_err(db_error("negative_line_patient"))?;
        let negative = NegativeLine {
            patient_id: patient.map(|patient| patient.id),
            fund_ids: funds.fund_ids_of(&line.fund_name),
            first_day: line.procedure_start_date,
            last_day: line.procedure_end_date,
            amount: line.amount,
        };
        let (first, last) = negative.window();
        let paid = self
            .refund_repository
            .find_paid_by_fund(negative.patient_id.clone(), first, last)
            .await
            .map_err(db_error("negative_line_sources"))?;

        let RefundSources { exact, nearby } = RefundSources::of(&negative, paid);
        let offered = |sources: Vec<PaidProcedure>| {
            sources
                .into_iter()
                .map(|paid| LineRefundSource::of(paid, line))
                .collect()
        };
        Ok(LineRefundSources {
            exact: offered(exact),
            nearby: offered(nearby),
        })
    }
}

impl LineRefundSource {
    fn of(paid: PaidProcedure, line: &NormalizedPdfLine) -> Self {
        Self {
            gap: paid.gap_with(line.amount),
            has_other_ssn: paid.has_other_ssn(&line.ssn),
            received_amount: paid.procedure.received_amount(),
            procedure_id: paid.procedure.id,
            patient_name: paid.patient_name,
            ssn: paid.patient_ssn,
            procedure_date: paid.procedure.procedure_date,
            payment_status: paid.procedure.payment_status,
        }
    }
}
