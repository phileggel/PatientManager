/**
 * Excel Import Gateway Service
 *
 * Simplified 4-step import workflow:
 * 1. Parse Excel file → extract raw entities with temp_ids (preview)
 * 2. User maps Excel amounts to procedure type IDs (UI step)
 * 3. Execute full import on backend → ImportExecutionResult
 * 4. Display result
 *
 * All orchestration (patients, funds, procedures) is handled backend-side.
 * The frontend only passes parsed_data and the type mapping to execute_excel_import.
 *
 * Layer 1 of the F27 typed-error pipeline: each function is a pure typed
 * pass-through over `commands.*`, surfacing `ExcelImportError` verbatim inside
 * `ServiceResult`. Translation happens at the render site (Layer 4) via the
 * feature presenter.
 */

import type {
  AmountsToMap,
  ExcelImportError,
  ImportExecutionResult,
  ParseExcelResponse,
  SaveExcelAmountMappingRequest,
  SheetsToImport,
} from "@/bindings";
import { commands } from "@/bindings";
import { logger } from "@/infra/logger";
import type { ServiceResult } from "@/types/api";

/**
 * Parse Excel file from file path.
 *
 * First step of import workflow. Extracts patients, funds, and procedures from Excel,
 * assigns temp_ids to all entities, and reports parsing issues (missing sheets, skipped rows).
 * No database writes occur at this step.
 *
 * @param filePath - Full file path to Excel file
 * @returns Service result with ParseExcelResponse containing parsed data and issues
 */
export async function parseExcelFile(
  filePath: string,
): Promise<ServiceResult<ParseExcelResponse, ExcelImportError>> {
  logger.info("Parsing Excel file");

  const result = await commands.parseExcelFile(filePath);
  if (result.status === "ok") {
    logger.info("Excel file parsed successfully", {
      patients: result.data.patients.length,
      funds: result.data.funds.length,
      procedures: result.data.procedures.length,
      skipped_rows: result.data.parsing_issues.skipped_rows.length,
      missing_sheets: result.data.parsing_issues.missing_sheets.length,
    });
    return { success: true, data: result.data };
  }
  logger.error("Failed to parse Excel file", { code: result.error.code });
  return { success: false, error: result.error };
}

/** The amounts of the selected sheets to map, each with its proposed type (EXI-110, EXI-252). */
export async function readExcelAmountsToMap(
  parsedData: ParseExcelResponse,
  selectedSheets: string[],
): Promise<ServiceResult<AmountsToMap, ExcelImportError>> {
  const result = await commands.readExcelAmountsToMap(parsedData, selectedSheets);
  if (result.status === "ok") {
    return { success: true, data: result.data };
  }
  logger.error("Failed to read the amounts to map", { code: result.error.code });
  return { success: false, error: result.error };
}

/** What the import would do to the month of each sheet: refuse it, or delete its recorded
 * procedures (EXI-168, EXI-173). `typeMapping` is null until the user maps the amounts. */
export async function readExcelSheetsToImport(
  parsedData: ParseExcelResponse,
  typeMapping: Record<string, string> | null,
  sheets: string[],
): Promise<ServiceResult<SheetsToImport, ExcelImportError>> {
  const result = await commands.readExcelSheetsToImport(parsedData, typeMapping, sheets);
  if (result.status === "ok") {
    return { success: true, data: result.data };
  }
  logger.error("Failed to read what the import would delete", { code: result.error.code });
  return { success: false, error: result.error };
}

/**
 * Persist the user's amount → procedure type mapping choices for future imports.
 * Fire-and-forget: failures are logged but do not block the import flow, so this
 * keeps its own try/catch and returns void rather than a ServiceResult.
 */
export async function saveExcelAmountMappings(
  mappings: SaveExcelAmountMappingRequest[],
): Promise<void> {
  try {
    const result = await commands.saveExcelAmountMappings(mappings);
    if (result.status !== "ok") {
      logger.error("Failed to save excel amount mappings", { code: result.error.code });
    }
  } catch (error) {
    // Only a Tauri transport exception can land here (a typed ExcelImportError
    // arrives via result.status === "error" above, not as a throw), so the raw
    // value is logged rather than a structured error code.
    logger.error("Exception saving excel amount mappings", { error });
  }
}

/**
 * Execute the full Excel import: create patients, funds, and procedures.
 *
 * The backend resolves temp_ids, finds or creates entities, and returns
 * counts of created/reused entities. latest_xx patient fields are updated.
 *
 * IMPORTANT: Pass the exact ParseExcelResponse from parseExcelFile without re-parsing.
 * The procedure_type_tmp_ids are random UUIDs generated at parse time; re-parsing
 * would generate different IDs that would not match the user's type mapping.
 *
 * @param parsedData - The ParseExcelResponse from parseExcelFile
 * @param typeMapping - Maps procedure_type_tmp_id → procedure_type_id (from user mapping step)
 * @param confirmedDeletions - Maps a sheet → the recorded procedures of its month the user agreed
 *   to delete (EXI-174)
 * @returns Service result with ImportExecutionResult
 */
export async function executeExcelImport(
  parsedData: ParseExcelResponse,
  typeMapping: Record<string, string>,
  selectedSheets: string[],
  confirmedDeletions: Record<string, number>,
): Promise<ServiceResult<ImportExecutionResult, ExcelImportError>> {
  logger.info("Executing Excel import", {
    patients: parsedData.patients.length,
    funds: parsedData.funds.length,
    procedures: parsedData.procedures.length,
    mappedTypes: Object.keys(typeMapping).length,
    selectedSheets,
  });

  const result = await commands.executeExcelImport(
    parsedData,
    typeMapping,
    selectedSheets,
    confirmedDeletions,
  );
  if (result.status === "ok") {
    logger.info("Excel import completed", {
      patients_created: result.data.patients_created,
      patients_reused: result.data.patients_reused,
      funds_created: result.data.funds_created,
      funds_reused: result.data.funds_reused,
      procedures_created: result.data.procedures_created,
      procedures_skipped: result.data.procedures_skipped,
    });
    return { success: true, data: result.data };
  }
  logger.error("Failed to execute Excel import", { code: result.error.code });
  return { success: false, error: result.error };
}
