import type {
  BankEntryEdit,
  BankManualMatchError,
  BankManualMatchResult,
  FundGroupCandidate,
  FundWireProcedureCandidate,
  FundWireSettlement,
} from "@/bindings";
import { commands } from "@/bindings";
import { logger } from "@/infra/logger";
import type { ServiceResult } from "@/types/api";

// A thrown IPC/serialization failure (the binding only throws on a genuine JS
// `Error`; typed backend errors come back as a `status: "error"` Result) is an
// infrastructure failure with no domain meaning — surface it as `DatabaseError`,
// the shared infra catch-all the presenter already maps.
const INFRA_FAILURE: BankManualMatchError = { code: "DatabaseError" };

/** What a command of the bindings answers. */
type CommandResult<T, E> = { status: "ok"; data: T } | { status: "error"; error: E };

/**
 * A command's Result, unchanged (FE-8); a thrown failure is `INFRA_FAILURE`.
 * The log names the command under `kind`, a key the logger writes as it is.
 */
export async function call<T>(
  name: keyof typeof commands,
  run: () => Promise<CommandResult<T, BankManualMatchError>>,
): Promise<ServiceResult<T, BankManualMatchError>> {
  try {
    const result = await run();
    if (result.status === "ok") return { success: true, data: result.data };
    logger.error("[bank-transfer] command failed", { kind: name, code: result.error.code });
    return { success: false, error: result.error };
  } catch (e) {
    logger.error("[bank-transfer] command threw", { kind: name, error: e });
    return { success: false, error: INFRA_FAILURE };
  }
}

// ── Fund Group Matching ─────────────────────────────────────────────────────

export async function getUnsettledFundGroups(
  transferDate: string,
): Promise<ServiceResult<FundGroupCandidate[], BankManualMatchError>> {
  logger.debug("[bank-transfer] getUnsettledFundGroups", { transferDate });
  return call("getUnsettledFundGroups", () => commands.getUnsettledFundGroups(transferDate));
}

/** BSM-060 — every fund's wire with the number of groups it settles. */
export async function getFundWires(): Promise<
  ServiceResult<FundWireSettlement[], BankManualMatchError>
> {
  logger.debug("[bank-transfer] getFundWires");
  return call("getFundWires", () => commands.getFundWires());
}

export async function getAllUnsettledFundGroups(): Promise<
  ServiceResult<FundGroupCandidate[], BankManualMatchError>
> {
  logger.debug("[bank-transfer] getAllUnsettledFundGroups");
  return call("getAllUnsettledFundGroups", () => commands.getAllUnsettledFundGroups());
}

export async function getFundGroupsByIds(
  groupIds: string[],
): Promise<ServiceResult<FundGroupCandidate[], BankManualMatchError>> {
  logger.debug("[bank-transfer] getFundGroupsByIds", { count: groupIds.length });
  return call("getFundGroupsByIds", () => commands.getFundGroupsByIds(groupIds));
}

export async function createFundTransfer(
  bankAccountId: string,
  transferDate: string,
  groupIds: string[],
): Promise<ServiceResult<BankManualMatchResult, BankManualMatchError>> {
  logger.info("[bank-transfer] createFundTransfer", { transferDate, groupCount: groupIds.length });
  return call("createFundTransfer", () =>
    commands.createFundTransfer(bankAccountId, transferDate, groupIds),
  );
}

/** BSM-050 — the open procedures of a fund, oldest first. */
export async function getOpenProceduresOfFund(
  fundId: string,
): Promise<ServiceResult<FundWireProcedureCandidate[], BankManualMatchError>> {
  logger.debug("[bank-transfer] getOpenProceduresOfFund");
  return call("getOpenProceduresOfFund", () => commands.getOpenProceduresOfFund(fundId));
}

/** BSM-051 — a fund's wire recorded on open procedures: their group is created and settled. */
export async function createFundWireFromProcedures(
  bankAccountId: string,
  transferDate: string,
  fundId: string,
  procedureIds: string[],
): Promise<ServiceResult<BankManualMatchResult, BankManualMatchError>> {
  logger.info("[bank-transfer] createFundWireFromProcedures", {
    transferDate,
    count: procedureIds.length,
  });
  try {
    const result = await commands.createFundWireFromProcedures(
      bankAccountId,
      transferDate,
      fundId,
      procedureIds,
    );
    if (result.status === "ok") return { success: true, data: result.data };
    logger.error("[bank-transfer] createFundWireFromProcedures failed", {
      code: result.error.code,
    });
    return { success: false, error: result.error };
  } catch (e) {
    logger.error("[bank-transfer] createFundWireFromProcedures exception", { error: e });
    return { success: false, error: INFRA_FAILURE };
  }
}

export async function updateFundTransfer(
  transferId: string,
  newTransferDate: string,
  newGroupIds: string[],
): Promise<ServiceResult<BankEntryEdit, BankManualMatchError>> {
  logger.info("[bank-transfer] updateFundTransfer", { transferId });
  return call("updateFundTransfer", () =>
    commands.updateFundTransfer(transferId, newTransferDate, newGroupIds),
  );
}

export async function deleteFundTransfer(
  transferId: string,
): Promise<ServiceResult<void, BankManualMatchError>> {
  logger.info("[bank-transfer] deleteFundTransfer", { transferId });
  try {
    const result = await commands.deleteFundTransfer(transferId);
    if (result.status === "ok") return { success: true, data: undefined };
    logger.error("[bank-transfer] deleteFundTransfer failed", { code: result.error.code });
    return { success: false, error: result.error };
  } catch (e) {
    logger.error("[bank-transfer] deleteFundTransfer exception", { error: e });
    return { success: false, error: INFRA_FAILURE };
  }
}

export async function getTransferFundGroupIds(
  transferId: string,
): Promise<ServiceResult<string[], BankManualMatchError>> {
  logger.debug("[bank-transfer] getTransferFundGroupIds", { transferId });
  return call("getTransferFundGroupIds", () => commands.getTransferFundGroupIds(transferId));
}

/** BSM-072, BSM-073 — what a selection of groups would total. */
export async function getFundGroupsTotal(
  groupIds: string[],
): Promise<ServiceResult<number, BankManualMatchError>> {
  logger.debug("[bank-transfer] getFundGroupsTotal", { count: groupIds.length });
  return call("getFundGroupsTotal", () => commands.getFundGroupsTotal(groupIds));
}
