import type {
  BankEntry,
  BankEntryEdit,
  BankEntryType,
  BankError,
  BankManualMatchError,
  BankManualMatchResult,
  DirectPaymentProcedureCandidate,
} from "@/bindings";
import { commands } from "@/bindings";
import { logger } from "@/infra/logger";
import type { ServiceResult } from "@/types/api";
import { call } from "../gateway";

export async function readDirectPayments(): Promise<ServiceResult<BankEntry[], BankError>> {
  logger.debug("[bank-transfer] readDirectPayments");
  const result = await commands.readDirectPayments();
  if (result.status === "ok") return { success: true, data: result.data };
  logger.error("[bank-transfer] readDirectPayments failed", { code: result.error.code });
  return { success: false, error: result.error };
}

export async function getEligibleProceduresForDirectPayment(
  paymentDate: string,
): Promise<ServiceResult<DirectPaymentProcedureCandidate[], BankManualMatchError>> {
  logger.debug("[bank-transfer] getEligibleProceduresForDirectPayment", { paymentDate });
  return call("getEligibleProceduresForDirectPayment", () =>
    commands.getEligibleProceduresForDirectPayment(paymentDate),
  );
}

export async function getAllEligibleProceduresForDirectPayment(): Promise<
  ServiceResult<DirectPaymentProcedureCandidate[], BankManualMatchError>
> {
  logger.debug("[bank-transfer] getAllEligibleProceduresForDirectPayment");
  return call("getAllEligibleProceduresForDirectPayment", () =>
    commands.getAllEligibleProceduresForDirectPayment(),
  );
}

export async function getProceduresByIds(
  procedureIds: string[],
): Promise<ServiceResult<DirectPaymentProcedureCandidate[], BankManualMatchError>> {
  logger.debug("[bank-transfer] getProceduresByIds", { count: procedureIds.length });
  return call("getProceduresByIds", () => commands.getProceduresByIds(procedureIds));
}

export async function createDirectTransfer(
  bankAccountId: string,
  transferDate: string,
  transferType: BankEntryType,
  procedureIds: string[],
): Promise<ServiceResult<BankManualMatchResult, BankManualMatchError>> {
  logger.info("[bank-transfer] createDirectTransfer", {
    transferDate,
    type: transferType,
    count: procedureIds.length,
  });
  return call("createDirectTransfer", () =>
    commands.createDirectTransfer(bankAccountId, transferDate, transferType, procedureIds),
  );
}

export async function updateDirectTransfer(
  transferId: string,
  newTransferDate: string,
  newProcedureIds: string[],
): Promise<ServiceResult<BankEntryEdit, BankManualMatchError>> {
  logger.info("[bank-transfer] updateDirectTransfer", { transferId });
  return call("updateDirectTransfer", () =>
    commands.updateDirectTransfer(transferId, newTransferDate, newProcedureIds),
  );
}

export async function deleteDirectTransfer(
  transferId: string,
): Promise<ServiceResult<void, BankManualMatchError>> {
  logger.info("[bank-transfer] deleteDirectTransfer", { transferId });
  const result = await call("deleteDirectTransfer", () =>
    commands.deleteDirectTransfer(transferId),
  );
  return result.success ? { success: true, data: undefined } : result;
}

export async function getTransferProcedureIds(
  transferId: string,
): Promise<ServiceResult<string[], BankManualMatchError>> {
  logger.debug("[bank-transfer] getTransferProcedureIds", { transferId });
  return call("getTransferProcedureIds", () => commands.getTransferProcedureIds(transferId));
}

/** BSM-072, BSM-073 — what a selection of procedures would total. */
export async function getProceduresTotal(
  procedureIds: string[],
): Promise<ServiceResult<number, BankManualMatchError>> {
  logger.debug("[bank-transfer] getProceduresTotal", { count: procedureIds.length });
  return call("getProceduresTotal", () => commands.getProceduresTotal(procedureIds));
}
