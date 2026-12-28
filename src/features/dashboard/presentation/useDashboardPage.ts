import { useState } from "react";
import { useTranslation } from "react-i18next";
import type { YearlyMetrics } from "@/bindings";
import { useBackendRead } from "@/infra/cache/useBackendRead";
import { logger } from "@/infra/logger";
import { toastService } from "@/ui/components/snackbar";
import { readYearlyMetrics } from "../gateway";

/** The dashboard's figures, read again on every change of a procedure, and the year shown. */
export function useDashboardPage() {
  const { t } = useTranslation("dashboard");
  const [metrics, setMetrics] = useState<YearlyMetrics | null>(null);
  const [selectedYear, setSelectedYear] = useState<number | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  useBackendRead(readYearlyMetrics, "procedure_updated", (result, isRefresh) => {
    setLoading(false);
    if (result.success) {
      setMetrics(result.data);
      // The latest year first shown stays shown when the figures are read again.
      setSelectedYear((shown) => shown ?? result.data.years[0]?.year ?? null);
      setError(null);
      return;
    }
    logger.error("[useDashboardPage] The figures could not be read", { code: result.error.code });
    if (isRefresh) toastService.showSilently("error", t("reload_failed"));
    else setError(t("load_failed"));
  });

  const yearOf = (year: number) => metrics?.years.find((y) => y.year === year);

  return {
    categories: metrics?.categories ?? [],
    availableYears: metrics?.years.map((y) => y.year) ?? [],
    selectedYear,
    setSelectedYear,
    // A year with no procedure and no payment is not in the figures: it shows empty.
    selected: selectedYear === null ? undefined : yearOf(selectedYear),
    previous: selectedYear === null ? undefined : yearOf(selectedYear - 1),
    loading,
    error,
  };
}
