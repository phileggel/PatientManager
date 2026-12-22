import { Search } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { DirectPaymentProcedureCandidate } from "@/bindings";
import { Button, ErrorNotice } from "@/ui/components";
import { useFormatters } from "@/ui/format/formatters";
import { useSelectProceduresPanel } from "./useSelectProceduresPanel";

interface SelectProceduresPanelProps {
  transferDate: string;
  selectedProcedureIds: string[];
  onSelectionChange: (procedureIds: string[]) => void;
  /** Currently linked procedures (DirectlyPaid) shown pre-selected in edit mode. */
  currentProcedures?: DirectPaymentProcedureCandidate[];
}

export function SelectProceduresPanel(props: SelectProceduresPanelProps) {
  const { selectedProcedureIds, currentProcedures } = props;
  const { t } = useTranslation("bank");
  const { formatCurrency, formatDate } = useFormatters();
  const {
    loading,
    loadFailed,
    isExpanded,
    searchQuery,
    setSearchQuery,
    filteredCandidates,
    getPatientName,
    toggleProcedure,
    handleExpand,
    needsDate,
  } = useSelectProceduresPanel(props);

  return (
    <div className="flex flex-col gap-2">
      <p className="text-sm font-medium text-m3-on-surface">
        {t("transfer.select_procedures.label")}
      </p>

      {/* Current procedures section — shown in edit mode */}
      {currentProcedures && currentProcedures.length > 0 && (
        <div className="flex flex-col gap-1">
          <p className="text-xs font-medium text-m3-on-surface-variant uppercase tracking-wide">
            {t("transfer.select_procedures.current")}
          </p>
          <div className="bg-m3-surface-container-low rounded-xl flex flex-col">
            {currentProcedures.map((proc) => (
              <label
                key={proc.procedure_id}
                className="flex items-center gap-3 px-3 py-3 hover:bg-m3-surface-container-high cursor-pointer transition-colors"
              >
                <input
                  id={`bank-transfer-procedure-current-check-${proc.procedure_id}`}
                  type="checkbox"
                  checked={selectedProcedureIds.includes(proc.procedure_id)}
                  onChange={() => toggleProcedure(proc)}
                  className="w-4 h-4 shrink-0"
                />
                <div className="flex flex-1 items-center justify-between gap-2 text-sm min-w-0">
                  <span
                    className="font-medium text-m3-on-surface truncate"
                    title={getPatientName(proc.patient_id)}
                  >
                    {getPatientName(proc.patient_id)}
                  </span>
                  <span className="text-m3-on-surface-variant text-xs whitespace-nowrap">
                    {formatDate(proc.procedure_date)}
                  </span>
                  <span className="font-semibold whitespace-nowrap text-m3-on-surface">
                    {formatCurrency(proc.billed_amount ?? 0)}
                  </span>
                </div>
              </label>
            ))}
          </div>
        </div>
      )}

      {/* R20 — search input, shown only in expanded mode */}
      {isExpanded && (
        <input
          id="bank-transfer-procedure-filter"
          type="text"
          value={searchQuery}
          onChange={(e) => setSearchQuery(e.target.value)}
          placeholder={t("transfer.select_procedures.filter_placeholder")}
          aria-label={t("transfer.select_procedures.filter_placeholder")}
          className="w-full px-3 py-2 text-sm border border-m3-outline/40 rounded-lg bg-transparent text-m3-on-surface focus:outline-none focus:ring-2 focus:ring-m3-primary"
        />
      )}

      {needsDate ? (
        <p
          id="bank-transfer-procedure-candidate-no-date"
          className="text-sm text-m3-on-surface-variant py-2"
        >
          {t("transfer.select_procedures.no_date")}
        </p>
      ) : loading ? (
        <p className="text-sm text-m3-on-surface-variant py-2">
          {t("transfer.select_procedures.loading")}
        </p>
      ) : loadFailed ? (
        <ErrorNotice
          id="bank-transfer-procedure-candidate-load-error"
          variant="text"
          className="py-2"
        >
          {t("transfer.select_procedures.load_error")}
        </ErrorNotice>
      ) : filteredCandidates.length === 0 ? (
        <p className="text-sm text-m3-on-surface-variant py-2">
          {isExpanded
            ? t("transfer.select_procedures.empty_all")
            : t("transfer.select_procedures.empty")}
        </p>
      ) : (
        <div
          id="bank-transfer-procedure-candidate-list"
          className="bg-m3-surface-container-low rounded-xl flex flex-col max-h-48 overflow-y-auto"
        >
          {filteredCandidates.map((proc) => (
            <label
              key={proc.procedure_id}
              className="flex items-center gap-3 px-3 py-3 hover:bg-m3-surface-container-high cursor-pointer transition-colors"
            >
              <input
                id={`bank-transfer-procedure-candidate-check-${proc.procedure_id}`}
                type="checkbox"
                checked={selectedProcedureIds.includes(proc.procedure_id)}
                onChange={() => toggleProcedure(proc)}
                className="w-4 h-4 shrink-0"
              />
              <div className="flex flex-1 items-center justify-between gap-2 text-sm min-w-0">
                <span
                  className="font-medium text-m3-on-surface truncate"
                  title={getPatientName(proc.patient_id)}
                >
                  {getPatientName(proc.patient_id)}
                </span>
                <span className="text-m3-on-surface-variant text-xs whitespace-nowrap">
                  {formatDate(proc.procedure_date)}
                </span>
                <span className="font-semibold whitespace-nowrap text-m3-on-surface">
                  {formatCurrency(proc.billed_amount ?? 0)}
                </span>
              </div>
            </label>
          ))}
        </div>
      )}

      {!isExpanded && (
        <Button
          id="bank-transfer-procedure-expand"
          type="button"
          variant="outline"
          size="sm"
          onClick={handleExpand}
          icon={<Search size={14} />}
        >
          {t("transfer.select_procedures.expand")}
        </Button>
      )}
    </div>
  );
}
