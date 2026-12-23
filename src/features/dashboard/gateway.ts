import { commands, type ProcedureError, type YearlyMetrics } from "@/bindings";
import type { ServiceResult } from "@/types/api";

/** #426 — the figures of every year with a procedure or a payment, the latest first. */
export async function readYearlyMetrics(): Promise<ServiceResult<YearlyMetrics, ProcedureError>> {
  const result = await commands.readYearlyMetrics();
  if (result.status === "ok") return { success: true, data: result.data };
  return { success: false, error: result.error };
}
