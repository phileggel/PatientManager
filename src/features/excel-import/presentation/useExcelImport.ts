import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type {
  ImportExecutionResult,
  ParseExcelResponse,
  SheetsToImport,
  SheetToImport,
} from "@/bindings";
import { useCacheStore } from "@/infra/cache/store";
import { logger } from "@/infra/logger";
import { useFormatters } from "@/ui/format/formatters";
import { soundService } from "@/ui/sound/soundService";
import { executeExcelImport, parseExcelFile, readExcelSheetsToImport } from "../api/gateway";
import { formatExcelImportError, formatImportFailure } from "../shared/presenter";
import { useAmountsToMap } from "./useAmountsToMap";

/** A refusal, its message already translated: the only error whose text is shown (FE-11). */
class RefusalShown extends Error {}

/** What an import would delete, and the mapping it waits with for the user's answer. */
interface Deletion {
  months: SheetsToImport;
  mapping: Record<string, string>;
}

type Step = "parsing" | "sheet_selection" | "mapping_procedure_types" | "importing" | "complete";

/** SND-013 — an import that left a selected month as it was is no success. */
const soundOf = ({ refused_sheets }: ImportExecutionResult) =>
  refused_sheets.length === 0 ? "saved" : "refused";

/** The import of one workbook, from its parse at mount to its result: the step it is at,
 * what each step answered, and the actions that move it on. */
export function useExcelImport(filePath: string) {
  const { t } = useTranslation("excel-import");
  const procedureTypes = useCacheStore((state) => state.procedureTypes);
  const { formatCurrency } = useFormatters();

  const [currentStep, setCurrentStep] = useState<Step>("parsing");
  const [isLoading, setIsLoading] = useState(false);
  const [loadingStatus, setLoadingStatus] = useState<string>("");
  const [error, setError] = useState<string | null>(null);
  // #621 — a failed import shows in the mapping modal; the user confirms again
  // from there, on the same parse (EXI-070).
  const [importError, setImportError] = useState<string | null>(null);

  // Parsed data from Excel (held in state so the mapping step can use it)
  const [parsed, setParsed] = useState<ParseExcelResponse | null>(null);

  const [sheetsToImport, setSheetsToImport] = useState<SheetToImport[] | null>(null);
  const [deletion, setDeletion] = useState<Deletion | null>(null);

  const { selectedSheets, amountsToMap, savedMappingsRead, readAmounts } = useAmountsToMap();

  // Final import result
  const [importResult, setImportResult] = useState<ImportExecutionResult | null>(null);

  /** Says a refusal or a failure: its sound, and the text to show. */
  const refusal = useCallback(
    (err: unknown) => {
      soundService.play("refused");
      return err instanceof RefusalShown ? err.message : t("common:error.unknown");
    },
    [t],
  );

  const handleFileSelect = useCallback(async () => {
    setError(null);
    setImportError(null);
    setCurrentStep("parsing");
    setIsLoading(true);
    setLoadingStatus(t("status.parsing"));

    try {
      logger.info("[useExcelImport] Starting import workflow", { filePath });

      const parseResult = await parseExcelFile(filePath);
      if (!parseResult.success) {
        // reviewer-frontend FP: storing only the translated string is the
        // terminal render form for this single-banner workflow (see PR #59).
        const { key, params } = formatExcelImportError(parseResult.error);
        throw new RefusalShown(t(key, params));
      }

      setParsed(parseResult.data);
      logger.info("[useExcelImport] Excel parsed successfully", {
        patients: parseResult.data.patients.length,
        funds: parseResult.data.funds.length,
        procedures: parseResult.data.procedures.length,
      });

      // If no procedures, skip sheet selection and mapping steps
      if (parseResult.data.procedures.length === 0) {
        logger.info(
          "[useExcelImport] No procedures to import, skipping sheet selection and mapping steps",
        );
        setIsLoading(false);
        setLoadingStatus("");

        setCurrentStep("importing");
        setIsLoading(true);

        const result = await executeExcelImport(parseResult.data, {}, [], {});
        if (!result.success) {
          const { key, params } = formatExcelImportError(result.error);
          throw new RefusalShown(t(key, params));
        }
        soundService.play(soundOf(result.data));
        setImportResult(result.data);
        setCurrentStep("complete");
        return;
      }

      // EXI-169 — without the numbers of its months, the import does not start.
      const months = await readExcelSheetsToImport(parseResult.data, null, parseResult.data.sheets);
      if (!months.success) {
        const { key, params } = formatExcelImportError(months.error);
        throw new RefusalShown(t(key, params));
      }
      setSheetsToImport(months.data.sheets);

      // Show sheet selection UI
      setCurrentStep("sheet_selection");
      setIsLoading(false);
    } catch (err) {
      setError(refusal(err));
      logger.error("[useExcelImport] Import workflow failed", { error: err });
      setCurrentStep("parsing");
    } finally {
      setIsLoading(false);
      setLoadingStatus("");
    }
  }, [filePath, t, refusal]);

  const hasParsedRef = useRef(false);
  useEffect(() => {
    if (hasParsedRef.current) return;
    hasParsedRef.current = true;
    void handleFileSelect();
  }, [handleFileSelect]);

  const handleSheetSelectionConfirm = useCallback(
    async (sheets: string[]) => {
      if (!parsed) return;
      setError(null);
      setIsLoading(true);
      try {
        const result = await readAmounts(parsed, sheets);
        if (!result.success) {
          const { key, params } = formatExcelImportError(result.error);
          throw new RefusalShown(t(key, params));
        }
        setCurrentStep("mapping_procedure_types");
      } catch (err) {
        setError(refusal(err));
        logger.error("[useExcelImport] Reading the amounts failed", { error: err });
      } finally {
        setIsLoading(false);
      }
    },
    [parsed, readAmounts, t, refusal],
  );

  /** Reads what the import deletes and asks the user about it; false when it deletes nothing. */
  const askDeletion = useCallback(
    async (parsedData: ParseExcelResponse, mapping: Record<string, string>) => {
      const months = await readExcelSheetsToImport(parsedData, mapping, selectedSheets);
      if (!months.success) {
        const { key, params } = formatExcelImportError(months.error);
        throw new RefusalShown(t(key, params));
      }
      const isAsked = months.data.procedures_to_delete > 0;
      if (isAsked) setDeletion({ months: months.data, mapping });
      return isAsked;
    },
    [selectedSheets, t],
  );

  const runImport = useCallback(
    async (mapping: Record<string, string>, confirmedDeletions: Record<string, number>) => {
      if (!parsed) return;

      setIsLoading(true);
      setCurrentStep("importing");
      setLoadingStatus(t("progress.importing"));

      logger.info("[useExcelImport] Procedure mapping completed, executing import", {
        mappedTypes: Object.keys(mapping).length,
        selectedSheets,
      });

      setImportError(null);
      try {
        const result = await executeExcelImport(
          parsed,
          mapping,
          selectedSheets,
          confirmedDeletions,
        );

        if (!result.success) {
          // EXI-174 — more to delete than was confirmed: the numbers are read and asked again;
          // unread, their refusal is what is shown.
          if (result.error.code === "DeletionNotConfirmed") await askDeletion(parsed, mapping);
          // EXI-151 — a gone type is named, with the amounts mapped to it.
          const message = formatImportFailure(result.error, {
            mapping,
            rows: amountsToMap,
            types: procedureTypes,
            formatAmount: formatCurrency,
          });
          throw new RefusalShown(t(message.key, message.params));
        }

        soundService.play(soundOf(result.data));
        setImportResult(result.data);
        setCurrentStep("complete");
        logger.info("[useExcelImport] Import workflow completed successfully", {
          result: result.data,
        });
      } catch (err) {
        setImportError(refusal(err));
        logger.error("[useExcelImport] Import execution failed", { error: err });
        setCurrentStep("mapping_procedure_types");
      } finally {
        setIsLoading(false);
        setLoadingStatus("");
      }
    },
    [parsed, askDeletion, t, refusal, selectedSheets, amountsToMap, procedureTypes, formatCurrency],
  );

  /** Imports, once the user has agreed to what it deletes (EXI-174). */
  const handleMappingComplete = useCallback(
    async (mapping: Record<string, string>) => {
      if (!parsed) return;
      setImportError(null);
      setIsLoading(true);
      try {
        if (await askDeletion(parsed, mapping)) return;
      } catch (err) {
        setImportError(refusal(err));
        logger.error("[useExcelImport] Reading what the import deletes failed", { error: err });
        return;
      } finally {
        setIsLoading(false);
      }
      await runImport(mapping, {});
    },
    [parsed, askDeletion, runImport, refusal],
  );

  const cancelDeletion = useCallback(() => setDeletion(null), []);

  const confirmDeletion = useCallback(() => {
    if (deletion === null) return;
    setDeletion(null);
    const confirmed = deletion.months.sheets.map(
      ({ sheet, procedures_to_delete }) => [sheet, procedures_to_delete] as const,
    );
    void runImport(deletion.mapping, Object.fromEntries(confirmed));
  }, [deletion, runImport]);

  const dismissError = useCallback(() => setError(null), []);

  /** Runs again the step that failed: reading the amounts, or the parse. */
  const retry = useCallback(
    () =>
      void (currentStep === "sheet_selection"
        ? handleSheetSelectionConfirm(selectedSheets)
        : handleFileSelect()),
    [currentStep, handleSheetSelectionConfirm, selectedSheets, handleFileSelect],
  );

  return {
    currentStep,
    isLoading,
    loadingStatus,
    error,
    importError,
    parsed,
    sheetsToImport,
    deletion: deletion?.months ?? null,
    cancelDeletion,
    confirmDeletion,
    amountsToMap,
    savedMappingsRead,
    procedureTypes,
    importResult,
    retry,
    dismissError,
    handleSheetSelectionConfirm,
    handleMappingComplete,
  };
}
