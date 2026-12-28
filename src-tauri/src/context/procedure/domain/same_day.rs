//! PRO-350, PRO-351 — a second procedure of one patient on one day, maybe the same one typed twice.

use super::Procedure;

impl Procedure {
    /// Those of the patient's `recorded` procedures that make this new one a second one on its
    /// day, in the order given. A negative one counts on neither side (PRO-351).
    pub(crate) fn already_on_its_day(&self, recorded: Vec<Procedure>) -> Vec<Procedure> {
        if self.billed_amount < 0 {
            return Vec::new();
        }
        recorded
            .into_iter()
            .filter(|other| other.patient_id == self.patient_id)
            .filter(|other| other.procedure_date == self.procedure_date)
            .filter(|other| other.billed_amount >= 0)
            .collect()
    }
}

#[cfg(test)]
#[path = "same_day_tests.rs"]
mod tests;
