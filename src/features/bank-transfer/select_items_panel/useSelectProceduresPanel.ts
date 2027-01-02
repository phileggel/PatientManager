import { useEffect, useState } from "react";
import type { DirectPaymentProcedureCandidate } from "@/bindings";
import { useCacheStore } from "@/infra/cache/store";
import { logger } from "@/infra/logger";
import {
  getAllEligibleProceduresForDirectPayment,
  getEligibleProceduresForDirectPayment,
} from "../direct_payment/gateway";
import { keptOutBy, useKeptTicked } from "./useKeptTicked";

interface UseSelectProceduresPanelProps {
  transferDate: string;
  selectedProcedureIds: string[];
  onSelectionChange: (procedureIds: string[]) => void;
  currentProcedures?: DirectPaymentProcedureCandidate[];
}

const procedure_id = (item: DirectPaymentProcedureCandidate) => item.procedure_id;

export function useSelectProceduresPanel({
  transferDate,
  selectedProcedureIds,
  onSelectionChange,
  currentProcedures,
}: UseSelectProceduresPanelProps) {
  const patients = useCacheStore((state) => state.patients);

  const [candidates, setCandidates] = useState<DirectPaymentProcedureCandidate[]>([]);
  const [loading, setLoading] = useState(false);
  const [loadFailed, setLoadFailed] = useState(false);
  // Track which date has been "expanded" — resets automatically when transferDate changes
  const [expandedDate, setExpandedDate] = useState<string | null>(null);
  // R20 — search input, only active in expanded mode
  const [searchQuery, setSearchQuery] = useState("");

  useEffect(() => {
    logger.info("[SelectProceduresPanel] mounted");
  }, []);

  useEffect(() => {
    // #459 — only the 7-day list needs the date; the broadened search runs without one.
    const isExpanded = expandedDate === transferDate;
    setLoadFailed(false);
    if (!transferDate && !isExpanded) {
      setCandidates([]);
      setLoading(false);
      return;
    }

    let active = true;
    setLoading(true);
    const promise = isExpanded
      ? getAllEligibleProceduresForDirectPayment()
      : getEligibleProceduresForDirectPayment(transferDate);

    promise
      .then((result) => {
        if (!active) return;
        if (result.success && result.data) {
          setCandidates(result.data);
        } else {
          logger.error("[SelectProceduresPanel] fetch failed", { code: result.error.code });
          setCandidates([]);
          setLoadFailed(true);
        }
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, [transferDate, expandedDate]);

  const isExpanded = expandedDate === transferDate;
  // The 7-day list waits for a date; the panel says so instead of vanishing (#459).
  const needsDate = !transferDate && !isExpanded;

  const getPatientName = (patientId: string): string =>
    patients.find((p) => p.id === patientId)?.name ?? patientId;

  const handleExpand = () => {
    setSearchQuery("");
    setExpandedDate(transferDate);
  };

  // Exclude current procedures from candidates to avoid duplicate rows
  const currentProcedureIds = new Set(currentProcedures?.map((p) => p.procedure_id) ?? []);

  // R20 — when expanded, filtered by patient name, SSN or procedure date; the
  // order is the backend's (BSM-071).
  const withoutCurrent = candidates.filter((c) => !currentProcedureIds.has(c.procedure_id));
  const filteredCandidates = isExpanded
    ? withoutCurrent.filter((c) => {
        if (!searchQuery.trim()) return true;
        const query = searchQuery.trim().toLowerCase();
        const patient = patients.find((p) => p.id === c.patient_id);
        return (
          patient?.name?.toLowerCase().includes(query) ||
          patient?.ssn?.toLowerCase().includes(query) ||
          c.procedure_date.includes(query)
        );
      })
    : withoutCurrent;

  // Current items have their own section.
  const { kept, remember } = useKeptTicked(
    [...(currentProcedures ?? []), ...filteredCandidates],
    selectedProcedureIds,
    procedure_id,
  );

  // The selection's total is the backend's (BSM-072, `useSelectionTotal`).
  const toggleProcedure = (proc: DirectPaymentProcedureCandidate) => {
    remember(proc);
    onSelectionChange(
      selectedProcedureIds.includes(proc.procedure_id)
        ? selectedProcedureIds.filter((id) => id !== proc.procedure_id)
        : [...selectedProcedureIds, proc.procedure_id],
    );
  };

  return {
    loading,
    loadFailed,
    isExpanded,
    searchQuery,
    setSearchQuery,
    filteredCandidates,
    kept,
    keptOutBy: keptOutBy({ isExpanded, typed: searchQuery, needsDate, loading, loadFailed }),
    getPatientName,
    toggleProcedure,
    handleExpand,
    needsDate,
  };
}
