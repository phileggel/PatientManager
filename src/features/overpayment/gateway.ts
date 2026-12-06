import {
  type CancelOverpaymentRequest,
  type CreateOverpaymentRequest,
  commands,
  type OverpaymentError,
  type ProcedureRefundInfo,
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

export async function getSourceBankAccount(
  sourceProcedureId: string,
): Promise<ServiceResult<string | null, OverpaymentError>> {
  logger.debug("Fetching the source's bank account", { sourceProcedureId });
  const result = await commands.getSourceBankAccount(sourceProcedureId);
  if (result.status === "ok") {
    return { success: true, data: result.data };
  }
  logger.error("Failed to fetch the source's bank account", { code: result.error.code });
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
