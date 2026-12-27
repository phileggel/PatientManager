import { useEffect, useState } from "react";
import type { FundGroupCandidate } from "@/bindings";
import { useCacheStore } from "@/infra/cache/store";
import { logger } from "@/infra/logger";
import { getAllUnsettledFundGroups, getUnsettledFundGroups } from "../gateway";
import { keptOutBy, useKeptTicked } from "./useKeptTicked";

interface UseSelectFundGroupsPanelProps {
  transferDate: string;
  selectedGroupIds: string[];
  onSelectionChange: (groupIds: string[]) => void;
  currentGroups?: FundGroupCandidate[];
}

const group_id = (item: FundGroupCandidate) => item.group_id;

export function useSelectFundGroupsPanel({
  transferDate,
  selectedGroupIds,
  onSelectionChange,
  currentGroups,
}: UseSelectFundGroupsPanelProps) {
  const funds = useCacheStore((state) => state.funds);

  const [candidates, setCandidates] = useState<FundGroupCandidate[]>([]);
  const [loading, setLoading] = useState(false);
  const [loadFailed, setLoadFailed] = useState(false);
  // Track which date has been "expanded" — resets automatically when transferDate changes
  const [expandedDate, setExpandedDate] = useState<string | null>(null);
  // R12 — fund filter input, only active in expanded mode
  const [fundFilter, setFundFilter] = useState("");

  useEffect(() => {
    logger.info("[SelectFundGroupsPanel] mounted");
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
    const promise = isExpanded ? getAllUnsettledFundGroups() : getUnsettledFundGroups(transferDate);

    promise
      .then((result) => {
        if (!active) return;
        if (result.success && result.data) {
          setCandidates(result.data);
        } else {
          logger.error("[SelectFundGroupsPanel] fetch failed", { code: result.error.code });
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

  const getFundName = (fundId: string): string =>
    funds.find((f) => f.id === fundId)?.name ?? fundId;

  const handleExpand = () => {
    setFundFilter("");
    setExpandedDate(transferDate);
  };

  // Exclude current groups from candidates to avoid duplicate rows
  const currentGroupIds = new Set(currentGroups?.map((g) => g.group_id) ?? []);

  // R12 — when expanded, filtered by fund name or identifier; the order is the
  // backend's (BSM-070).
  const withoutCurrent = candidates.filter((c) => !currentGroupIds.has(c.group_id));
  const filteredCandidates = isExpanded
    ? withoutCurrent.filter((c) => {
        if (!fundFilter.trim()) return true;
        const query = fundFilter.trim().toLowerCase();
        const fund = funds.find((f) => f.id === c.fund_id);
        return (
          fund?.name.toLowerCase().includes(query) ||
          fund?.fund_identifier.toLowerCase().includes(query)
        );
      })
    : withoutCurrent;

  // Current items have their own section.
  const { kept, remember } = useKeptTicked(
    [...(currentGroups ?? []), ...filteredCandidates],
    selectedGroupIds,
    group_id,
  );

  // The selection's total is the backend's (BSM-072, `useSelectionTotal`).
  const toggleGroup = (group: FundGroupCandidate) => {
    remember(group);
    onSelectionChange(
      selectedGroupIds.includes(group.group_id)
        ? selectedGroupIds.filter((id) => id !== group.group_id)
        : [...selectedGroupIds, group.group_id],
    );
  };

  return {
    loading,
    loadFailed,
    isExpanded,
    fundFilter,
    setFundFilter,
    filteredCandidates,
    kept,
    keptOutBy: keptOutBy({ isExpanded, typed: fundFilter, needsDate, loading, loadFailed }),
    getFundName,
    toggleGroup,
    handleExpand,
    needsDate,
  };
}
