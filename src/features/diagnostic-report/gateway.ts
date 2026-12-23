import { save } from "@tauri-apps/plugin-dialog";
import { commands, type DiagnosticReportError, type DiagnosticReportResult } from "@/bindings";
import { logger } from "@/infra/logger";
import { e2eOverride } from "@/lib/e2e";
import type { ServiceResult } from "@/types/api";

/** DGR-011 — where to save the diagnostic report. */
export async function pickDiagnosticReportPath(
  title: string,
  defaultPath: string,
  filterName: string,
): Promise<string | null> {
  return e2eOverride("pickDiagnosticReportPath", async () =>
    save({
      title,
      defaultPath,
      filters: [{ name: filterName, extensions: ["txt"] }],
    }),
  );
}

/**
 * DGR-020 — writes the diagnostic report to `destPath` and returns its support
 * code. The path comes from a native save dialog.
 *
 * @returns the typed error on failure (F27 pass-through — never throws).
 */
export async function generateDiagnosticReport(
  destPath: string,
): Promise<ServiceResult<DiagnosticReportResult, DiagnosticReportError>> {
  logger.info("[diagnostic-report] generateDiagnosticReport");
  const result = await commands.generateDiagnosticReport(destPath);
  if (result.status === "error") {
    logger.error("[diagnostic-report] generateDiagnosticReport failed", { error: result.error });
    return { success: false, error: result.error };
  }
  return { success: true, data: result.data };
}
