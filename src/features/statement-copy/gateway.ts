import { open, save } from "@tauri-apps/plugin-dialog";
import { commands, type StatementCopy, type StatementCopyError } from "@/bindings";
import { logger } from "@/infra/logger";
import { e2eOverride } from "@/lib/e2e";
import type { ServiceResult } from "@/types/api";

/** The statement to copy, a PDF. */
export async function pickStatementToCopyPath(
  title: string,
  filterName: string,
): Promise<string | null> {
  return e2eOverride("pickStatementToCopyPath", async () => {
    const result = await open({
      title,
      multiple: false,
      // On Linux the filter tells capitals apart.
      filters: [{ name: filterName, extensions: ["pdf", "PDF"] }],
    });
    return typeof result === "string" ? result : null;
  });
}

/** ASC-032 — where to save the copy. */
export async function pickStatementCopyPath(
  title: string,
  defaultPath: string,
  filterName: string,
): Promise<string | null> {
  return e2eOverride("pickStatementCopyPath", async () =>
    save({ title, defaultPath, filters: [{ name: filterName, extensions: ["txt"] }] }),
  );
}

/** Makes the copy and gives it to be read; the backend holds it until it is saved. */
export async function prepareStatementCopy(
  filePath: string,
): Promise<ServiceResult<StatementCopy, StatementCopyError>> {
  logger.info("[statement-copy] prepareStatementCopy");
  const result = await commands.prepareStatementCopy(filePath);
  if (result.status === "error") {
    logger.error("[statement-copy] prepareStatementCopy failed", { code: result.error.code });
    return { success: false, error: result.error };
  }
  return { success: true, data: result.data };
}

/** ASC-032 — writes the copy prepared last. */
export async function saveStatementCopy(
  destPath: string,
): Promise<ServiceResult<void, StatementCopyError>> {
  logger.info("[statement-copy] saveStatementCopy");
  const result = await commands.saveStatementCopy(destPath);
  if (result.status === "error") {
    logger.error("[statement-copy] saveStatementCopy failed", { code: result.error.code });
    return { success: false, error: result.error };
  }
  return { success: true, data: undefined };
}

/** ASC-014 — gives up the copy the backend holds, or the one it is preparing. */
export async function discardStatementCopy(): Promise<void> {
  await commands.discardStatementCopy();
}
