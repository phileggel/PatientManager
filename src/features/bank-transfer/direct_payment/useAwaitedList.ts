import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import type { DirectPaymentProcedureCandidate, Patient } from "@/bindings";
import { useCacheStore } from "@/infra/cache/store";
import { useBackendRead } from "@/infra/cache/useBackendRead";
import { logger } from "@/infra/logger";
import { toastService } from "@/ui/components/snackbar";
import { useSelectionTotal } from "../shared/useSelectionTotal";
import { getAllEligibleProceduresForDirectPayment } from "./gateway";

const TAG = "[useAwaitedList]";

interface AwaitedParts {
  /** Ticked, and left out by the search (DPY-033). */
  kept: DirectPaymentProcedureCandidate[];
  list: DirectPaymentProcedureCandidate[];
  /** Found by the search, and expected from a fund (DPY-030A). */
  fromFund: DirectPaymentProcedureCandidate[];
}

/** DPY-030, DPY-030A, DPY-033 — where each procedure shows; the order is the backend's. */
function awaitedParts(
  procedures: DirectPaymentProcedureCandidate[],
  patients: Map<string, Patient>,
  searchTerm: string,
  tickedIds: string[],
): AwaitedParts {
  const query = searchTerm.trim().toLowerCase();
  const isShown = (procedure: DirectPaymentProcedureCandidate) => {
    if (!query) return procedure.awaits_direct_payment;
    const patient = patients.get(procedure.patient_id);
    return [patient?.name, patient?.ssn].some((text) => text?.toLowerCase().includes(query));
  };
  const shown = procedures.filter(isShown);
  return {
    kept: procedures.filter((p) => tickedIds.includes(p.procedure_id) && !isShown(p)),
    list: shown.filter((p) => p.payment_method !== "FUND"),
    fromFund: shown.filter((p) => p.payment_method === "FUND"),
  };
}

/** The procedures that wait for a direct payment, searched and ticked. */
export function useAwaitedList() {
  const { t } = useTranslation("bank");
  const patients = useCacheStore((state) => state.patients);
  // None while the first read has not answered.
  const [procedures, setProcedures] = useState<DirectPaymentProcedureCandidate[] | null>(null);
  const [loadFailed, setLoadFailed] = useState(false);
  const [searchTerm, setSearchTerm] = useState("");
  const [chosenIds, setChosenIds] = useState<string[]>([]);

  useBackendRead(
    getAllEligibleProceduresForDirectPayment,
    "procedure_updated",
    (result, isRefresh) => {
      if (result.success) {
        setProcedures(result.data);
        setLoadFailed(false);
        return;
      }
      logger.error(TAG, "procedures not read", { code: result.error.code });
      if (isRefresh) {
        toastService.showSilently("error", t("transfer.select_procedures.load_error"));
      } else setLoadFailed(true);
    },
  );

  const patientOf = useMemo(() => new Map(patients.map((p) => [p.id, p])), [patients]);
  const all = procedures ?? [];
  // One paid or deleted elsewhere is no longer there to be paid.
  const ticked = all.filter((p) => chosenIds.includes(p.procedure_id));
  const tickedIds = ticked.map((p) => p.procedure_id);

  return {
    ...awaitedParts(all, patientOf, searchTerm, tickedIds),
    isLoading: procedures === null && !loadFailed,
    loadFailed,
    /** Whether a search could find anything. */
    isAnyPayable: all.length > 0,
    searchTerm,
    setSearchTerm,
    patientOf,
    ticked,
    tickedIds,
    /** DPY-031, DPY-031A — the method of the payment; none while every one is a fund's. */
    method: ticked.find((p) => p.payment_method !== "FUND")?.payment_method ?? null,
    totalAmountMillis: useSelectionTotal("procedures", tickedIds),
    toggle: (id: string) =>
      setChosenIds(
        tickedIds.includes(id) ? tickedIds.filter((other) => other !== id) : [...tickedIds, id],
      ),
    untickAll: () => setChosenIds([]),
  };
}

export type AwaitedState = ReturnType<typeof useAwaitedList>;
