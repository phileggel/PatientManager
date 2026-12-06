import {
  commands,
  type FundPaymentGroup,
  type FundPaymentGroupEdit,
  type FundPaymentGroupEditData,
  type FundPaymentManualManagementError,
  type Procedure,
} from "@/bindings";
import { logger } from "@/infra/logger";
import type { ServiceResult } from "@/types";

export async function readProceduresByIds(ids: string[]): Promise<ServiceResult<Procedure[]>> {
  logger.debug("Fetching procedures by ids", { count: ids.length });
  try {
    const result = await commands.readProceduresByIds(ids);
    if (result.status === "ok") {
      return { success: true, data: result.data };
    } else {
      // Cross-feature read of a procedure_orchestration command: keep this
      // gateway's string envelope by surfacing the stable error code. Typed
      // adoption belongs to the fund-payment feature's own migration.
      logger.error("Failed to fetch procedures by ids", { code: result.error.code });
      return { success: false, error: result.error.code };
    }
  } catch (error) {
    logger.error("Exception fetching procedures by ids", { error });
    return { success: false, error: String(error) };
  }
}

export async function getUnpaidProceduresByFund(
  fundId: string,
): Promise<ServiceResult<Procedure[]>> {
  logger.debug("Fetching unpaid procedures by fund", { fundId });
  try {
    const result = await commands.getUnpaidProceduresByFund(fundId);

    if (result.status === "ok") {
      logger.info("Unpaid procedures fetched", { fundId, count: result.data.length });
      return { success: true, data: result.data };
    } else {
      // Cross-feature read: keep the string envelope via the stable error code.
      logger.error("Failed to fetch unpaid procedures", { code: result.error.code });
      return { success: false, error: result.error.code };
    }
  } catch (error) {
    logger.error("Exception fetching unpaid procedures", { error });
    return { success: false, error: String(error) };
  }
}

export async function createFundPayment(
  fundId: string,
  paymentDate: string,
  selectedProcedures: Procedure[],
): Promise<ServiceResult<FundPaymentGroup, FundPaymentManualManagementError>> {
  logger.info("Creating payment group with selected procedures", {
    fundId,
    paymentDate,
    count: selectedProcedures.length,
  });

  const result = await commands.createFundPaymentGroup(
    fundId,
    paymentDate,
    selectedProcedures.map((p) => p.id),
  );

  if (result.status === "ok") {
    logger.info("Payment group created", { id: result.data.id, count: selectedProcedures.length });
    return { success: true, data: result.data };
  }
  logger.error("Failed to create payment group", { error: result.error });
  return { success: false, error: result.error };
}

export async function deleteFundPaymentGroup(
  groupId: string,
): Promise<ServiceResult<void, FundPaymentManualManagementError>> {
  logger.info("Deleting fund payment group", { groupId });
  const result = await commands.deleteFundPaymentGroup(groupId);

  if (result.status === "ok") {
    logger.info("Fund payment group deleted", { groupId });
    return { success: true, data: undefined };
  }
  logger.error("Failed to delete fund payment group", { error: result.error });
  return { success: false, error: result.error };
}

export async function updatePaymentGroupWithProcedures(
  groupId: string,
  paymentDate: string,
  selectedProcedures: Procedure[],
): Promise<ServiceResult<FundPaymentGroupEdit, FundPaymentManualManagementError>> {
  logger.info("Updating payment group with selected procedures", {
    groupId,
    paymentDate,
    count: selectedProcedures.length,
  });

  const result = await commands.updateFundPaymentGroupWithProcedures(
    groupId,
    paymentDate,
    selectedProcedures.map((p) => p.id),
  );

  if (result.status === "ok") {
    logger.info("Payment group edit answered", {
      id: groupId,
      outcome: result.data.outcome,
      count: selectedProcedures.length,
    });
    return { success: true, data: result.data };
  }
  logger.error("Failed to update payment group", { error: result.error });
  return { success: false, error: result.error };
}

export async function getFundPaymentGroupEditData(
  groupId: string,
  fundId: string,
): Promise<ServiceResult<FundPaymentGroupEditData, FundPaymentManualManagementError>> {
  logger.debug("Fetching fund payment group edit data", { groupId, fundId });
  const result = await commands.getFundPaymentGroupEditData(groupId, fundId);

  if (result.status === "ok") {
    logger.info("Fund payment group edit data fetched", {
      groupId,
      currentCount: result.data.current_procedures.length,
      availableCount: result.data.available_procedures.length,
    });
    return { success: true, data: result.data };
  }
  logger.error("Failed to fetch fund payment group edit data", { error: result.error });
  return { success: false, error: result.error };
}
