import {
  type CancelOverpaymentRequest,
  type CreateOverpaymentRequest,
  commands,
  type LinkedRefund,
  type LinkRefundRequest,
  type OverpaymentError,
  type ProcedureRefundInfo,
  type RefundSource,
  type RefundSourceList,
} from "@/bindings";
import { logger } from "@/infra/logger";
import type { ServiceResult } from "@/types";

export async function createOverpayment(
  request: CreateOverpaymentRequest,
): Promise<ServiceResult<null, OverpaymentError>> {
  logger.info("Creating overpayment refund", { source_procedure_id: request.source_procedure_id });
  const result = await commands.createOverpayment(request);
  if (result.status === "ok") {
    logger.info("Overpayment refund created", {
      source_procedure_id: request.source_procedure_id,
    });
    return { success: true, data: null };
  }
  logger.error("Failed to create overpayment refund", { code: result.error.code });
  return { success: false, error: result.error };
}

/** REF-046 — the refund read as recording would, nothing written. */
export async function checkOverpayment(
  request: CreateOverpaymentRequest,
): Promise<ServiceResult<null, OverpaymentError>> {
  const result = await commands.checkOverpayment(request);
  if (result.status === "ok") {
    return { success: true, data: null };
  }
  logger.info("Overpayment refund refused by the check", { code: result.error.code });
  return { success: false, error: result.error };
}

export async function cancelOverpayment(
  request: CancelOverpaymentRequest,
): Promise<ServiceResult<null, OverpaymentError>> {
  logger.info("Cancelling overpayment refund", {
    source_procedure_id: request.source_procedure_id,
  });
  const result = await commands.cancelOverpayment(request);
  if (result.status === "ok") {
    logger.info("Overpayment refund cancelled", {
      source_procedure_id: request.source_procedure_id,
    });
    return { success: true, data: null };
  }
  logger.error("Failed to cancel overpayment refund", { code: result.error.code });
  return { success: false, error: result.error };
}

export async function getRefundSource(
  sourceProcedureId: string,
): Promise<ServiceResult<RefundSource, OverpaymentError>> {
  logger.debug("Reading the refund's source", { sourceProcedureId });
  const result = await commands.getRefundSource(sourceProcedureId);
  if (result.status === "ok") {
    return { success: true, data: result.data };
  }
  logger.error("Failed to read the refund's source", { code: result.error.code });
  return { success: false, error: result.error };
}

export async function getProcedureRefundBySource(
  sourceProcedureId: string,
): Promise<ServiceResult<ProcedureRefundInfo | null, OverpaymentError>> {
  logger.debug("Fetching procedure refund by source", { sourceProcedureId });
  const result = await commands.getProcedureRefundBySource(sourceProcedureId);
  if (result.status === "ok") {
    return { success: true, data: result.data };
  }
  logger.error("Failed to fetch procedure refund", { code: result.error.code });
  return { success: false, error: result.error };
}

export async function getProcedureRefundByRefundProcedure(
  refundProcedureId: string,
): Promise<ServiceResult<ProcedureRefundInfo | null, OverpaymentError>> {
  logger.debug("Fetching procedure refund by refund procedure", { refundProcedureId });
  const result = await commands.getProcedureRefundByRefundProcedure(refundProcedureId);
  if (result.status === "ok") {
    return { success: true, data: result.data };
  }
  logger.error("Failed to fetch procedure refund by refund procedure", { code: result.error.code });
  return { success: false, error: result.error };
}

/** REF-251, REF-252 — the procedures a negative line may take back. */
export async function getRefundSources(
  refundProcedureId: string,
): Promise<ServiceResult<RefundSourceList, OverpaymentError>> {
  logger.debug("Reading the sources of a negative line", { refundProcedureId });
  const result = await commands.getRefundSources(refundProcedureId);
  if (result.status === "ok") {
    return { success: true, data: result.data };
  }
  logger.error("Failed to read the sources of a negative line", { code: result.error.code });
  return { success: false, error: result.error };
}

/** REF-253 — link a negative line to the procedure it takes back. */
export async function linkRefund(
  request: LinkRefundRequest,
): Promise<ServiceResult<null, OverpaymentError>> {
  logger.info("Linking a negative line", { refund_procedure_id: request.refund_procedure_id });
  const result = await commands.linkRefund(request);
  if (result.status === "ok") {
    return { success: true, data: null };
  }
  logger.error("Failed to link a negative line", { code: result.error.code });
  return { success: false, error: result.error };
}

/** The linked refund a procedure is the source or the line of, null when there is none. */
export async function getLinkedRefund(
  procedureId: string,
): Promise<ServiceResult<LinkedRefund | null, OverpaymentError>> {
  logger.debug("Reading a linked refund", { procedureId });
  const result = await commands.getLinkedRefund(procedureId);
  if (result.status === "ok") {
    return { success: true, data: result.data };
  }
  logger.error("Failed to read a linked refund", { code: result.error.code });
  return { success: false, error: result.error };
}
