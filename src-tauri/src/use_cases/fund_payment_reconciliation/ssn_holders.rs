//! Who holds the SSN of a line no procedure was found for (FPA-247), so that a link to
//! another patient's procedure is confirmed first.

use std::collections::HashMap;

use super::dto::{LineSsnHolder, ReconciliationMatch};
use super::error::FundPaymentReconciliationError;
use super::service::{db_error, ReconciliationService};

impl ReconciliationService {
    /// Gives each such line the patient holding its SSN, read in one query (BE-28), and
    /// tells the procedures offered that are another patient's. Of several holders, it is
    /// the first row read, as for a created procedure (FPA-259).
    pub(super) async fn name_ssn_holders(
        &self,
        matches: &mut [ReconciliationMatch],
    ) -> Result<(), FundPaymentReconciliationError> {
        let ssns: Vec<String> = matches
            .iter()
            .filter_map(|found| match found {
                ReconciliationMatch::NotFoundIssue { pdf_line, .. } => Some(pdf_line.ssn.clone()),
                _ => None,
            })
            .collect();
        if ssns.is_empty() {
            return Ok(());
        }
        let mut holders: HashMap<String, LineSsnHolder> = HashMap::new();
        for patient in self
            .patient_repository
            .find_patients_by_ssns(&ssns)
            .await
            .map_err(db_error("line_ssn_holders"))?
        {
            if let Some(ssn) = patient.ssn {
                holders
                    .entry(ssn)
                    .or_insert(LineSsnHolder { name: patient.name });
            }
        }
        for found in matches {
            if let ReconciliationMatch::NotFoundIssue {
                pdf_line,
                nearby_candidates,
                ssn_holder,
                ..
            } = found
            {
                *ssn_holder = holders.get(&pdf_line.ssn).cloned();
                for candidate in nearby_candidates {
                    candidate.is_other_patients =
                        ssn_holder.is_some() && candidate.ssn != pdf_line.ssn;
                }
            }
        }
        Ok(())
    }
}
