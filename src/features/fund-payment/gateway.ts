import {
  type CarePeriod,
  commands,
  type FundPaymentGroup,
  type FundPaymentGroupEdit,
  type FundPaymentGroupEditData,
  type FundPaymentManualManagementError,
  type Procedure,
} from "@/bindings";
import { logger } from "@/infra/logger";
import type { ServiceResult } from "@/types";

/** FPM-361 — the care period of every payment. */
export async function getFundPaymentCarePeriods(): Promise<
  ServiceResult<CarePeriod[], FundPaymentManualManagementError>
> {
  const result = await commands.getFundPaymentCarePeriods();

  if (result.status === "ok") {
    return { success: true, data: result.data };
  }
  logger.error("Failed to read the care periods", { code: result.error.code });
  return { success: false, error: result.error };
}

export async function getCreatedProceduresByFund(
  fundId: string,
): Promise<ServiceResult<Procedure[]>> {
  logger.debug("Fetching created procedures by fund", { fundId });
  try {
    const result = await commands.getCreatedProceduresByFund(fundId);

    if (result.status === "ok") {
      logger.info("Created procedures fetched", { fundId, count: result.data.length });
      return { success: true, data: result.data };
    } else {
      // Cross-feature read: keep the string envelope via the stable error code.
      logger.error("Failed to fetch created procedures", { code: result.error.code });
      return { success: false, error: result.error.code };
    }
  } catch (error) {
    logger.error("Exception fetching created procedures", { error });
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
): Promise<ServiceResult<FundPaymentGroupEditData, FundPaymentManualManagementError>> {
  logger.debug("Fetching fund payment group edit data", { groupId });
  const result = await commands.getFundPaymentGroupEditData(groupId);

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

/** FPM-560 — the total the group would have with these procedures. */
export async function getFundPaymentGroupTotalWith(
  groupId: string,
  procedureIds: string[],
): Promise<ServiceResult<number, FundPaymentManualManagementError>> {
  const result = await commands.getFundPaymentGroupTotalWith(groupId, procedureIds);

  if (result.status === "ok") {
    return { success: true, data: result.data };
  }
  logger.error("Failed to compute the total of a payment group", { error: result.error });
  return { success: false, error: result.error };
}

/** FPM-520 — the total a new payment of these procedures would have. */
export async function getNewFundPaymentTotal(
  procedureIds: string[],
): Promise<ServiceResult<number, FundPaymentManualManagementError>> {
  try {
    const result = await commands.getNewFundPaymentGroupTotal(procedureIds);
    return result.status === "ok"
      ? { success: true, data: result.data }
      : { success: false, error: result.error };
  } catch (error) {
    logger.error("Exception reading the total of a new payment", { error });
    return { success: false, error: { code: "DatabaseError" } };
  }
}
