import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { logger } from "@/infra/logger";
import { ErrorNotice, FormModal } from "@/ui/components";
import { Button } from "@/ui/components/button";
import { DeletionConfirmationDialog } from "./components/DeletionConfirmationDialog";
import { ImportErrorBanner } from "./components/ImportErrorBanner";
import { ImportResultBanner } from "./components/ImportResultBanner";
import { ParsingReportModal } from "./components/ParsingReportModal";
import { ProcedureTypeMappingStep } from "./components/ProcedureTypeMappingStep";
import { ProgressIndicator } from "./components/ProgressIndicator";
import { SheetSelectionStep } from "./components/SheetSelectionStep";
import { useExcelImport } from "./useExcelImport";

interface ImportExcelPageProps {
  filePath: string;
  onClose: () => void;
}

export function ImportExcelPage({ filePath, onClose }: ImportExcelPageProps) {
  const { t } = useTranslation("excel-import");

  useEffect(() => {
    logger.info("[ImportExcelPage] mounted");
  }, []);

  const {
    currentStep,
    isLoading,
    loadingStatus,
    error,
    importError,
    parsed,
    sheetsToImport,
    deletion,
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
  } = useExcelImport(filePath);
  const [showParsingReport, setShowParsingReport] = useState(false);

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
            onRetry={retry}
            // The step stays: a failed parse is on "parsing" already.
            onDismiss={dismissError}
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
        {currentStep === "sheet_selection" && sheetsToImport !== null && (
          <SheetSelectionStep
            sheets={sheetsToImport}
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
              savedMappingsRead={savedMappingsRead}
              procedureTypes={procedureTypes}
              onMappingComplete={handleMappingComplete}
              isLoading={isLoading}
            />
          )}
        </FormModal>

        <DeletionConfirmationDialog
          deletion={deletion}
          refusal={importError}
          onCancel={cancelDeletion}
          onConfirm={confirmDeletion}
        />

        {currentStep === "complete" && importResult && (
          <div className="space-y-4">
            <ImportResultBanner
              result={importResult}
              onViewReport={() => setShowParsingReport(true)}
            />

            {importResult.outcome === "Complete" && (
              <div className="flex gap-2">
                <Button
                  id="excel-import-view-report"
                  variant="secondary"
                  onClick={() => setShowParsingReport(true)}
                >
                  {t("result.view_report")}
                </Button>
              </div>
            )}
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
