//! Which recorded procedures block the months an import replaces (EXI-163), and what
//! to undo on each, in order (EXI-164 to EXI-167).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::context::bank::{BankEntry, BankEntryLinkRepository, BankEntryService};
use crate::context::fund::{FundPaymentGroup, FundPaymentService, FundService};
use crate::context::patient::PatientService;
use crate::context::procedure::{
    Procedure, ProcedureRefund, ProcedureRefundRepository, ProcedureService,
};
use crate::shared::logger::BACKEND;
use crate::use_cases::excel_import::dto::{BlockingProcedure, ProcedureHold};
use crate::use_cases::excel_import::error::ExcelImportError;

/// The month (YYYY-MM) a procedure is dated in.
pub(super) fn month_of(procedure: &Procedure) -> String {
    procedure.procedure_date.format("%Y-%m").to_string()
}

/// Logs what could not be read; the import then stops before any write.
fn read_failed<E: std::fmt::Debug>(what: &'static str) -> impl FnOnce(E) -> ExcelImportError {
    move |e| {
        tracing::error!(target: BACKEND, err = ?e, what, "Failed to read what blocks a month");
        ExcelImportError::ImportFailed
    }
}

/// Reads the procedures that block a month, and everything that holds them.
pub struct BlockedMonthReader {
    pub procedures: Arc<ProcedureService>,
    pub patients: Arc<PatientService>,
    pub funds: Arc<FundService>,
    pub payments: Arc<FundPaymentService>,
    pub bank_entries: Arc<BankEntryService>,
    pub bank_links: Arc<dyn BankEntryLinkRepository>,
    pub refunds: Arc<dyn ProcedureRefundRepository>,
}

impl BlockedMonthReader {
    /// EXI-163 — the procedures that block each of these months (YYYY-MM), sorted; a
    /// month nothing blocks is absent.
    pub(super) async fn read(
        &self,
        months: &[String],
    ) -> Result<HashMap<String, Vec<BlockingProcedure>>, ExcelImportError> {
        let mut by_month: HashMap<String, Vec<BlockingProcedure>> = HashMap::new();
        if months.is_empty() {
            return Ok(by_month);
        }
        let blocking = self
            .procedures
            .find_blocking_in_months(months)
            .await
            .map_err(read_failed("procedures"))?;
        if blocking.is_empty() {
            return Ok(by_month);
        }
        let records = self.read_records(&blocking).await?;
        for procedure in &blocking {
            by_month
                .entry(month_of(procedure))
                .or_default()
                .push(records.blocking_procedure(procedure));
        }
        for procedures in by_month.values_mut() {
            procedures.sort_by_cached_key(|p| {
                let name = p.patient_name.as_deref().map(str::to_lowercase);
                (p.procedure_date, name.is_none(), name, p.billed_amount)
            });
        }
        Ok(by_month)
    }

    async fn read_records(&self, blocking: &[Procedure]) -> Result<Records, ExcelImportError> {
        let blocking_ids: HashSet<&str> = blocking.iter().map(|p| p.id.as_str()).collect();
        let groups: Vec<FundPaymentGroup> = self
            .payments
            .read_all_groups()
            .await
            .map_err(read_failed("fund payments"))?
            .into_iter()
            .filter(|group| {
                let mut lines = group.lines.iter();
                lines.any(|line| blocking_ids.contains(line.procedure_id.as_str()))
            })
            .collect();

        let mut ids: HashSet<String> = blocking_ids.iter().map(|id| id.to_string()).collect();
        ids.extend(
            groups
                .iter()
                .flat_map(|group| group.lines.iter().map(|line| line.procedure_id.clone())),
        );
        let held: Vec<String> = ids.iter().cloned().collect();
        let refunds = self
            .refunds
            .find_by_procedures(&held)
            .await
            .map_err(read_failed("refunds"))?;
        for refund in &refunds {
            ids.insert(refund.source_procedure_id.clone());
            ids.insert(refund.refund_procedure_id.clone());
        }
        let procedures = self
            .procedures
            .read_procedures_by_ids(ids.into_iter().collect())
            .await
            .map_err(read_failed("held procedures"))?;

        let blocking_ids: Vec<String> = blocking.iter().map(|p| p.id.clone()).collect();
        let group_ids: Vec<String> = groups.iter().map(|group| group.id.clone()).collect();
        let entry_of_group = self
            .bank_links
            .find_entries_of_fund_groups(&group_ids)
            .await
            .map_err(read_failed("bank entries of the payments"))?;
        let entry_of_procedure = self
            .bank_links
            .find_entries_of_procedures(&blocking_ids)
            .await
            .map_err(read_failed("bank entries of the procedures"))?;

        Ok(Records {
            groups,
            refunds,
            procedures: procedures.into_iter().map(|p| (p.id.clone(), p)).collect(),
            entry_of_group,
            entry_of_procedure,
            entries: self
                .bank_entries
                .read_all_transfers()
                .await
                .map_err(read_failed("bank entries"))?,
            fund_names: self
                .funds
                .read_all_funds()
                .await
                .map_err(read_failed("funds"))?
                .into_iter()
                .map(|fund| (fund.id, fund.name))
                .collect(),
            patient_names: self
                .patients
                .get_all_patients()
                .await
                .map_err(read_failed("patients"))?
                .into_iter()
                .filter_map(|patient| Some((patient.id, patient.name?)))
                .collect(),
        })
    }
}

/// What is recorded around the blocking procedures.
struct Records {
    /// The fund payment groups that hold one of them.
    groups: Vec<FundPaymentGroup>,
    /// The refunds that name one of them, or another procedure of their groups.
    refunds: Vec<ProcedureRefund>,
    procedures: HashMap<String, Procedure>,
    /// (group, bank entry) and (procedure, bank entry).
    entry_of_group: Vec<(String, String)>,
    entry_of_procedure: Vec<(String, String)>,
    entries: Vec<BankEntry>,
    fund_names: HashMap<String, String>,
    patient_names: HashMap<String, String>,
}

impl Records {
    fn blocking_procedure(&self, procedure: &Procedure) -> BlockingProcedure {
        BlockingProcedure {
            procedure_id: procedure.id.clone(),
            procedure_date: procedure.procedure_date,
            patient_name: self.patient_names.get(&procedure.patient_id).cloned(),
            billed_amount: procedure.billed_amount,
            payment_status: procedure.payment_status,
            holds: self.holds_of(procedure),
        }
    }

    /// EXI-164 — what holds the procedure, in the order to undo it.
    fn holds_of(&self, procedure: &Procedure) -> Vec<ProcedureHold> {
        let own = self.refunds.iter().find(|refund| {
            refund.source_procedure_id == procedure.id || refund.refund_procedure_id == procedure.id
        });
        let own_hold = own.and_then(|refund| {
            Some(ProcedureHold::Refund {
                date: refund.refund_date,
                amount: self.amount_of(refund)?,
            })
        });
        // EXI-165 — cancelling the refund removes its own procedure, group and bank entry.
        if own.is_some_and(|own| !own.is_linked() && own.refund_procedure_id == procedure.id) {
            return own_hold.into_iter().collect();
        }

        let groups: Vec<&FundPaymentGroup> = self
            .groups
            .iter()
            .filter(|group| holds_line(group, &procedure.id))
            .collect();
        let mut holds = self.other_refunds(&groups, own);
        holds.extend(own_hold);
        holds.extend(
            procedure
                .written_off_on()
                .map(|date| ProcedureHold::WriteOff { date }),
        );
        holds.extend(self.bank_entries(procedure, &groups));
        holds.extend(groups.into_iter().map(|group| ProcedureHold::FundPayment {
            date: group.payment_date,
            amount: group.total_amount,
            fund_name: self.fund_names.get(&group.fund_id).cloned(),
            other_month_procedures: self.dated_outside(group, &month_of(procedure)),
        }));
        holds
    }

    /// EXI-166 — the refunds of other procedures that keep one of these groups (REF-257):
    /// its overpaid procedures', and those linked to one of its lines.
    fn other_refunds(
        &self,
        groups: &[&FundPaymentGroup],
        own: Option<&ProcedureRefund>,
    ) -> Vec<ProcedureHold> {
        let in_groups = |id: &str| groups.iter().any(|group| holds_line(group, id));
        let mut kept: Vec<(&ProcedureRefund, &str)> = self
            .refunds
            .iter()
            .filter(|refund| own.is_none_or(|own| own.id != refund.id))
            .filter_map(|refund| {
                if in_groups(&refund.source_procedure_id) {
                    Some((refund, refund.source_procedure_id.as_str()))
                } else if refund.is_linked() && in_groups(&refund.refund_procedure_id) {
                    Some((refund, refund.refund_procedure_id.as_str()))
                } else {
                    None
                }
            })
            .collect();
        kept.sort_by_key(|(refund, _)| refund.refund_date);
        kept.into_iter()
            .filter_map(|(refund, held)| {
                let patient = &self.procedures.get(held)?.patient_id;
                Some(ProcedureHold::OtherRefund {
                    date: refund.refund_date,
                    amount: self.amount_of(refund)?,
                    patient_name: self.patient_names.get(patient).cloned(),
                })
            })
            .collect()
    }

    /// The bank entries that pay the procedure or settle its groups.
    fn bank_entries(
        &self,
        procedure: &Procedure,
        groups: &[&FundPaymentGroup],
    ) -> Vec<ProcedureHold> {
        let direct = self.entry_of_procedure.iter();
        let direct = direct.filter(|(id, _)| *id == procedure.id);
        let settling = self.entry_of_group.iter();
        let settling = settling.filter(|(id, _)| groups.iter().any(|group| group.id == *id));
        let entry_ids: HashSet<&str> = direct.chain(settling).map(|(_, e)| e.as_str()).collect();
        self.entries
            .iter()
            .filter(|entry| entry_ids.contains(entry.id.as_str()))
            .map(|entry| ProcedureHold::BankEntry {
                date: entry.transfer_date,
                amount: entry.amount,
                entry_type: entry.transfer_type,
            })
            .collect()
    }

    /// EXI-167 — how many procedures of the group are dated outside the month.
    fn dated_outside(&self, group: &FundPaymentGroup, month: &str) -> u32 {
        let outside = group.lines.iter().filter(|line| {
            self.procedures
                .get(&line.procedure_id)
                .is_some_and(|procedure| month_of(procedure) != month)
        });
        outside.count() as u32
    }

    /// What the refund took back: its own procedure's amount. That procedure is always
    /// stored (a foreign key); were it not, the report would miss the refund, so it is
    /// logged.
    fn amount_of(&self, refund: &ProcedureRefund) -> Option<i64> {
        let procedure = self.procedures.get(&refund.refund_procedure_id);
        if procedure.is_none() {
            tracing::warn!(target: BACKEND, refund_id = %refund.id, "A refund has no procedure");
        }
        procedure.map(|procedure| procedure.billed_amount)
    }
}

fn holds_line(group: &FundPaymentGroup, procedure_id: &str) -> bool {
    let mut lines = group.lines.iter();
    lines.any(|line| line.procedure_id == procedure_id)
}
