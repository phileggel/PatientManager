//! The procedure a negative line finds already there (FPA-041): the one a deleted
//! payment, or a removal from it, left waiting.

use std::collections::{HashMap, HashSet};

use super::data::FundCache;
use super::dto::{DbMatch, NormalizedPdfLine};
use super::error::FundPaymentReconciliationError;
use super::service::{db_error, ReconciliationService};

impl ReconciliationService {
    /// FPA-041 — the waiting procedure of each negative line that has one, by line
    /// index. Each is taken once, the lines in the order of the PDF.
    pub(super) async fn waiting_procedures(
        &self,
        lines: &[&NormalizedPdfLine],
        funds: &FundCache,
    ) -> Result<HashMap<u32, DbMatch>, FundPaymentReconciliationError> {
        let negative: Vec<&NormalizedPdfLine> = lines
            .iter()
            .copied()
            .filter(|line| line.amount < 0)
            .collect();
        let days = || negative.iter().map(|line| line.procedure_start_date);
        let (Some(first), Some(last)) = (days().min(), days().max()) else {
            return Ok(HashMap::new());
        };
        let ssns: HashSet<String> = negative.iter().map(|line| line.ssn.clone()).collect();

        let mut waiting = self
            .procedure_repository
            .find_procedures_by_ssns_and_date_range_with_ssn(
                &ssns.into_iter().collect::<Vec<_>>(),
                first,
                last,
            )
            .await
            .map_err(db_error("negative_line_procedures"))?;
        // `Created` and in no fund-payment group.
        let in_no_group: HashSet<String> = self
            .procedure_repository
            .find_unreconciled_by_date_range(first, last)
            .await
            .map_err(db_error("negative_line_waiting"))?
            .into_iter()
            .map(|row| row.procedure_id)
            .collect();
        waiting.retain(|(_, procedure)| in_no_group.contains(&procedure.id));

        let mut taken = HashMap::new();
        for line in negative {
            let Some(fund_id) = funds.fund_id_of(&line.fund_name) else {
                continue;
            };
            let found = waiting.iter().position(|(ssn, procedure)| {
                *ssn == line.ssn
                    && procedure.billed_amount == line.amount
                    && procedure.procedure_date == line.procedure_start_date
                    && procedure.fund_id.as_ref() == Some(&fund_id)
            });
            if let Some(index) = found {
                let (_, procedure) = waiting.remove(index);
                taken.insert(
                    line.line_index,
                    DbMatch {
                        procedure_id: procedure.id,
                        procedure_date: procedure.procedure_date,
                        fund_id: procedure.fund_id,
                        amount: Some(procedure.billed_amount),
                        anomalies: Vec::new(),
                    },
                );
            }
        }
        Ok(taken)
    }
}
