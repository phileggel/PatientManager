//! A refund the fund took back itself, linked to the overpaid procedure from the
//! negative line of its statement (REF-250 to REF-256). Only procedures change: no
//! payment, no bank entry. They are still written on this use case's unit of work, not
//! on one of the procedure context (BE-18, case 2), because cancelling a recorded
//! refund writes to three contexts and needs it anyway.

use crate::context::fund::{same_funds, FundPaymentGroup, FundPaymentGroupStatus};
use crate::context::procedure::{PaidProcedure, Procedure, ProcedureRefund, RefundSources};
use crate::shared::logger::BACKEND;

use super::domain::{LinkRefundRequest, LinkedRefund, RefundSourceCandidate, RefundSourceList};
use super::error::{OverpaymentError, OverpaymentTask};
use super::orchestrator::OverpaymentOrchestrator;
use super::uow::{link_refund, unlink_refund, RefundLink};

impl OverpaymentOrchestrator {
    /// REF-251, REF-252 — the procedures a validated negative line may take back.
    pub async fn get_refund_sources(
        &self,
        refund_procedure_id: &str,
    ) -> Result<RefundSourceList, OverpaymentError> {
        let (line, _) = self.read_linkable_line(refund_procedure_id).await?;
        let looked_for = line.as_negative_line(self.same_fund_ids(&line).await?);
        let (first, last) = looked_for.window();
        let paid = self
            .procedure_refund_repo
            .find_paid_by_fund(looked_for.patient_id.clone(), first, last)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "REF-251: paid procedures not read");
                OverpaymentTask::DatabaseError
            })?;

        let sources = RefundSources::of(&looked_for, paid);
        let candidates = |list: Vec<PaidProcedure>| {
            list.into_iter()
                .map(|paid| RefundSourceCandidate::of(paid, line.billed_amount))
                .collect()
        };
        Ok(RefundSourceList {
            exact: candidates(sources.exact),
            nearby: candidates(sources.nearby),
        })
    }

    /// REF-253 — the line becomes the refund of the source, all or nothing.
    pub async fn link_refund(&self, req: LinkRefundRequest) -> Result<(), OverpaymentError> {
        let source = self
            .procedure_service
            .read_procedure(&req.source_procedure_id)
            .await?
            .ok_or_else(|| OverpaymentTask::SourceProcedureNotFound {
                id: req.source_procedure_id.clone(),
            })?;
        if !source.is_refundable() {
            return Err(OverpaymentTask::SourceNotRefundable.into());
        }
        let (line, group) = self.read_linkable_line(&req.refund_procedure_id).await?;

        let link = RefundLink {
            refund: ProcedureRefund::linked(&source, &line, group.id, group.payment_date),
            line: line.become_refund_of(&source),
            source: source.become_overpaid(),
        };
        link_refund(self.transactions.as_ref(), link)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "link_refund: nothing written");
                OverpaymentTask::DatabaseError
            })?;
        self.procedure_service.notify_procedures_updated();
        tracing::info!(
            target: BACKEND,
            source_procedure_id = %req.source_procedure_id,
            refund_procedure_id = %req.refund_procedure_id,
            "Negative line linked to the overpaid procedure"
        );
        Ok(())
    }

    /// REF-256 — the link goes, the line stays in its group as the others.
    /// `source` already follows its wire (REF-259).
    pub(super) async fn cancel_linked_refund(
        &self,
        source: Procedure,
        refund: ProcedureRefund,
    ) -> Result<(), OverpaymentError> {
        let line = self.read_refund_procedure(&refund).await?;
        let group = self.read_refund_group(&refund).await?;
        let link = RefundLink {
            line: line.undo_refund(group.status == FundPaymentGroupStatus::BankPaid),
            refund,
            source,
        };
        unlink_refund(self.transactions.as_ref(), link)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "cancel_linked_refund: nothing written");
                OverpaymentTask::DatabaseError
            })?;
        self.procedure_service.notify_procedures_updated();
        Ok(())
    }

    /// The linked refund a procedure is the source or the line of, if any.
    pub async fn get_linked_refund(
        &self,
        procedure_id: &str,
    ) -> Result<Option<LinkedRefund>, OverpaymentError> {
        let failed = |e: anyhow::Error| {
            tracing::error!(target: BACKEND, err = ?e, "Linked refund not read");
            OverpaymentTask::DatabaseError
        };
        let by_source = self
            .procedure_refund_repo
            .find_by_source_procedure_id(procedure_id)
            .await
            .map_err(failed)?;
        let refund = match by_source {
            Some(refund) => Some(refund),
            None => self
                .procedure_refund_repo
                .find_by_refund_procedure_id(procedure_id)
                .await
                .map_err(failed)?,
        };
        let Some(refund) = refund.filter(ProcedureRefund::is_linked) else {
            return Ok(None);
        };

        let line = self.read_refund_procedure(&refund).await?;
        let group = self.read_refund_group(&refund).await?;
        let source = self.source_once_cancelled(&refund).await?;
        Ok(Some(LinkedRefund {
            source_received_amount: source.received_amount(),
            source_procedure_id: source.id,
            source_patient_id: source.patient_id,
            source_procedure_date: source.procedure_date,
            source_status_once_cancelled: source.payment_status,
            refund_amount: line.billed_amount,
            payment_date: group.payment_date,
        }))
    }

    /// The recorded funds that are the line's own (FPA-055).
    async fn same_fund_ids(&self, line: &Procedure) -> Result<Vec<String>, OverpaymentError> {
        let funds = self.fund_service.read_all_funds().await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "REF-251: funds not read");
            OverpaymentTask::DatabaseError
        })?;
        let own = funds.iter().find(|f| Some(&f.id) == line.fund_id.as_ref());
        Ok(own
            .map(|own| same_funds(&funds, &own.fund_identifier))
            .unwrap_or_default()
            .into_iter()
            .map(|fund| fund.id.clone())
            .collect())
    }

    /// REF-254 — the line and its group, or the refusal.
    async fn read_linkable_line(
        &self,
        procedure_id: &str,
    ) -> Result<(Procedure, FundPaymentGroup), OverpaymentError> {
        let line = self
            .procedure_service
            .read_procedure(procedure_id)
            .await?
            .filter(Procedure::is_linkable_line)
            .ok_or(OverpaymentTask::LineNotLinkable)?;
        let group_id = self
            .group_of(procedure_id)
            .await?
            .ok_or(OverpaymentTask::LineNotLinkable)?;
        let group = self.read_group(&group_id).await?;
        Ok((line, group))
    }

    async fn read_refund_procedure(
        &self,
        refund: &ProcedureRefund,
    ) -> Result<Procedure, OverpaymentError> {
        Ok(self
            .procedure_service
            .read_procedure(&refund.refund_procedure_id)
            .await?
            .ok_or_else(|| {
                tracing::error!(target: BACKEND, refund_id = %refund.id, "A refund has no procedure");
                OverpaymentTask::DatabaseError
            })?)
    }

    async fn read_refund_group(
        &self,
        refund: &ProcedureRefund,
    ) -> Result<FundPaymentGroup, OverpaymentError> {
        self.read_group(&refund.refund_fund_payment_group_id).await
    }

    /// A group another record names: not found, the data is broken.
    async fn read_group(&self, group_id: &str) -> Result<FundPaymentGroup, OverpaymentError> {
        Ok(self
            .fund_payment_service
            .read_group(group_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, group_id = %group_id, "Fund payment not read");
                OverpaymentTask::DatabaseError
            })?
            .ok_or_else(|| {
                tracing::error!(target: BACKEND, group_id = %group_id, "A refund's fund payment is missing");
                OverpaymentTask::DatabaseError
            })?)
    }
}
