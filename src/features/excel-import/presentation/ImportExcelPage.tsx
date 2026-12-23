import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { ImportExecutionResult, ParseExcelResponse } from "@/bindings";
import { useCacheStore } from "@/infra/cache/store";
import { logger } from "@/infra/logger";
import { ErrorNotice, FormModal } from "@/ui/components";
import { Button } from "@/ui/components/button";
import { useFormatters } from "@/ui/format/formatters";
import { executeExcelImport, parseExcelFile } from "../api/gateway";
import { formatExcelImportError, formatImportFailure } from "../shared/presenter";
import { ImportErrorBanner } from "./components/ImportErrorBanner";
import { ImportResultBanner } from "./components/ImportResultBanner";
import { ParsingReportModal } from "./components/ParsingReportModal";
import { ProcedureTypeMappingStep } from "./components/ProcedureTypeMappingStep";
import { ProgressIndicator } from "./components/ProgressIndicator";
import { SheetSelectionStep } from "./components/SheetSelectionStep";
import { useAmountsToMap } from "./useAmountsToMap";

interface ImportExcelPageProps {
  filePath: string;
  onClose: () => void;
}

type Step = "parsing" | "sheet_selection" | "mapping_procedure_types" | "importing" | "complete";

export function ImportExcelPage({ filePath, onClose }: ImportExcelPageProps) {
  const { t } = useTranslation("excel-import");

  const procedureTypes = useCacheStore((state) => state.procedureTypes);
  const { formatCurrency } = useFormatters();

  useEffect(() => {
    logger.info("[ImportExcelPage] mounted");
  }, []);

  const [currentStep, setCurrentStep] = useState<Step>("parsing");
  const [isLoading, setIsLoading] = useState(false);
  const [loadingStatus, setLoadingStatus] = useState<string>("");
  const [error, setError] = useState<string | null>(null);
  // #621 — a failed import shows in the mapping modal; the user confirms again
  // from there, on the same parse (EXI-070).
  const [importError, setImportError] = useState<string | null>(null);
  const [showParsingReport, setShowParsingReport] = useState(false);

  // Parsed data from Excel (held in state so the mapping step can use it)
  const [parsed, setParsed] = useState<ParseExcelResponse | null>(null);

  const { selectedSheets, amountsToMap, readAmounts } = useAmountsToMap();

  // Final import result
  const [importResult, setImportResult] = useState<ImportExecutionResult | null>(null);

  const handleFileSelect = useCallback(async () => {
    setError(null);
    setImportError(null);
    setCurrentStep("parsing");
    setIsLoading(true);
    setLoadingStatus(t("status.parsing"));

    try {
      logger.info("[ImportExcelPage] Starting import workflow", { filePath });

      const parseResult = await parseExcelFile(filePath);
      if (!parseResult.success) {
        // reviewer-frontend FP: storing only the translated string is the
        // terminal render form for this single-banner workflow (see PR #59).
        const { key, params } = formatExcelImportError(parseResult.error);
        throw new Error(t(key, params));
      }

      setParsed(parseResult.data);
      logger.info("[ImportExcelPage] Excel parsed successfully", {
        patients: parseResult.data.patients.length,
        funds: parseResult.data.funds.length,
        procedures: parseResult.data.procedures.length,
      });

      // If no procedures, skip sheet selection and mapping steps
      if (parseResult.data.procedures.length === 0) {
        logger.info(
          "[ImportExcelPage] No procedures to import, skipping sheet selection and mapping steps",
        );
        setIsLoading(false);
        setLoadingStatus("");

        setCurrentStep("importing");
        setIsLoading(true);

        const result = await executeExcelImport(parseResult.data, {}, []);
        if (!result.success) {
          const { key, params } = formatExcelImportError(result.error);
          throw new Error(t(key, params));
        }
        setImportResult(result.data);
        setCurrentStep("complete");
        return;
      }

      // Show sheet selection UI
      setCurrentStep("sheet_selection");
      setIsLoading(false);
    } catch (err) {
      const errorMessage = err instanceof Error ? err.message : String(err);
      setError(errorMessage);
      logger.error("[ImportExcelPage] Import workflow failed", { error: errorMessage });
      setCurrentStep("parsing");
    } finally {
      setIsLoading(false);
      setLoadingStatus("");
    }
  }, [filePath, t]);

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
          throw new Error(t(key, params));
        }
        setCurrentStep("mapping_procedure_types");
      } catch (err) {
        const errorMessage = err instanceof Error ? err.message : String(err);
        setError(errorMessage);
        logger.error("[ImportExcelPage] Reading the amounts failed", { error: errorMessage });
      } finally {
        setIsLoading(false);
      }
    },
    [parsed, readAmounts, t],
  );

  const handleMappingComplete = useCallback(
    async (mapping: Record<string, string>) => {
      if (!parsed) return;

      setIsLoading(true);
      setCurrentStep("importing");
      setLoadingStatus(t("progress.importing"));

      logger.info("[ImportExcelPage] Procedure mapping completed, executing import", {
        mappedTypes: Object.keys(mapping).length,
        selectedSheets,
      });

      setImportError(null);
      try {
        const result = await executeExcelImport(parsed, mapping, selectedSheets);

        if (!result.success) {
          // EXI-151 — a gone type is named, with the amounts mapped to it.
          const message = formatImportFailure(result.error, {
            mapping,
            rows: amountsToMap,
            types: procedureTypes,
            formatAmount: formatCurrency,
          });
          throw new Error(t(message.key, message.params));
        }

        setImportResult(result.data);
        setCurrentStep("complete");
        logger.info("[ImportExcelPage] Import workflow completed successfully", {
          result: result.data,
        });
      } catch (err) {
        const errorMessage = err instanceof Error ? err.message : String(err);
        setImportError(errorMessage);
        logger.error("[ImportExcelPage] Import execution failed", { error: errorMessage });
        setCurrentStep("mapping_procedure_types");
      } finally {
        setIsLoading(false);
        setLoadingStatus("");
      }
    },
    [parsed, t, selectedSheets, amountsToMap, procedureTypes, formatCurrency],
  );

  const handleMappingModalClose = useCallback(() => {
    if (!isLoading) {
      onClose();
    }
  }, [isLoading, onClose]);

  return (
    <div className="flex flex-col h-full">
      {/* Fixed Progress Indicator */}
      <div className="sticky top-0 z-10 bg-m3-surface">
        <ProgressIndicator
          currentStep={currentStep}
          steps={["parsing", "sheet_selection", "mapping_procedure_types", "importing", "complete"]}
        />
      </div>

      {/* Scrollable Content */}
      <div className="flex-1 overflow-y-auto p-6 gap-6 flex flex-col">
        {error && (
          <ImportErrorBanner
            message={error}
            onRetry={() =>
              void (currentStep === "sheet_selection"
                ? handleSheetSelectionConfirm(selectedSheets)
                : handleFileSelect())
            }
            // The step stays: a failed parse is on "parsing" already.
            onDismiss={() => setError(null)}
          />
        )}

        {importResult && (
          <ParsingReportModal
            isOpen={showParsingReport}
            report={importResult}
            onClose={() => setShowParsingReport(false)}
          />
        )}

        {/* Sheet Selection Step */}
        {currentStep === "sheet_selection" && parsed !== null && (
          <SheetSelectionStep
            sheets={parsed.sheets}
            onConfirm={handleSheetSelectionConfirm}
            isLoading={isLoading}
          />
        )}

        {/* Procedure Type Mapping Modal */}
        <FormModal
          id="excel-mapping-procedure-types-modal"
          // #621 — the modal stays open while its import runs, so a failure
          // returns to the user's own choices, not to the defaults.
          isOpen={
            parsed !== null &&
            (currentStep === "mapping_procedure_types" ||
              (currentStep === "importing" && parsed.procedures.length > 0))
          }
          title={t("mapping.modal_title")}
          onClose={handleMappingModalClose}
          maxWidth="max-w-3xl"
          maxHeight="max-h-[80vh]"
        >
          {importError && (
            <ErrorNotice
              id="excel-import-mapping-failure"
              className="mb-4"
              title={t("status.import_failed")}
            >
              {importError}
            </ErrorNotice>
          )}
          {parsed && (
            <ProcedureTypeMappingStep
              procedureMappings={amountsToMap}
              procedureTypes={procedureTypes}
              onMappingComplete={handleMappingComplete}
              isLoading={isLoading}
            />
          )}
        </FormModal>

        {currentStep === "complete" && importResult && (
          <div className="space-y-4">
            <ImportResultBanner result={importResult} />

            <div className="flex gap-2">
              <Button
                id="excel-import-view-report"
                variant="secondary"
                onClick={() => setShowParsingReport(true)}
              >
                {t("result.view_report")}
              </Button>
            </div>
          </div>
        )}

        {(currentStep === "parsing" || currentStep === "importing") && isLoading && (
          <div className="rounded-xl bg-m3-primary/10 p-4 text-center">
            <p className="text-m3-primary">{loadingStatus || t("status.parsing")}</p>
          </div>
        )}
      </div>
    </div>
  );
}
