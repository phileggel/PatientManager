import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { Procedure } from "@/bindings";
import { toastService } from "@/ui/components/snackbar";
import { useFormatters } from "@/ui/format/formatters";
import type { useShownProcedures } from "./useShownProcedures";

const HIGHLIGHT_MS = 5000;

const rowOf = (id: string) => document.getElementById(`procedure-row-${id}`);

/**
 * #1242 — the procedures just added are easy to find: once the window that adds them closes,
 * the list goes to the last one, all of them highlighted for a moment. When the list does not
 * show it, a message says why and offers to.
 */
export function useAddedProcedures(
  shown: ReturnType<typeof useShownProcedures>,
  /** Reads the list again; false when it could not. */
  reloadRows: () => Promise<boolean>,
) {
  const { t } = useTranslation("procedure");
  const { formatDate } = useFormatters();
  const added = useRef<Procedure[]>([]);
  const reloaded = useRef<Promise<boolean>>(Promise.resolve(true));
  // What the closed window added, until the list read again says whether it shows it.
  const [toFind, setToFind] = useState<{ procedures: Procedure[]; isJustAdded: boolean } | null>(
    null,
  );
  const [highlightedIds, setHighlightedIds] = useState<string[]>([]);
  // The message's button acts on this page: the message goes with it.
  const page = useRef<AbortController>(undefined);
  useEffect(() => {
    const controller = new AbortController();
    page.current = controller;
    return () => controller.abort();
  }, []);

  const handleAdded = useCallback(
    (procedure: Procedure) => {
      added.current.push(procedure);
      reloaded.current = reloadRows();
    },
    [reloadRows],
  );

  /** `isJustAdded`: the last addition closed the window, and nothing said yet that it was done. */
  const handleClosed = useCallback(
    async (isJustAdded: boolean) => {
      const procedures = added.current;
      added.current = [];
      if (procedures.length === 0) return;
      if (await reloaded.current) setToFind({ procedures, isJustAdded });
      else if (isJustAdded) toastService.show("success", t("state.added"));
    },
    [t],
  );

  const { shownRows, isLoading, isMonthShown, showMonthOf } = shown;
  useEffect(() => {
    const last = toFind?.procedures.at(-1);
    if (!toFind || !last || isLoading) return;
    setToFind(null);
    const highlight = () => setHighlightedIds(toFind.procedures.map((procedure) => procedure.id));
    if (shownRows.some((row) => row.id === last.id)) {
      highlight();
      if (toFind.isJustAdded) toastService.show("success", t("state.added"));
      return;
    }
    const date = last.procedure_date;
    const message = isMonthShown(date)
      ? t("state.added_filtered_out")
      : t("state.added_other_month", { date: formatDate(date) });
    toastService.show("success", message, {
      label: t("action.show_added"),
      signal: page.current?.signal,
      onClick: () => {
        showMonthOf(date);
        highlight();
      },
    });
  }, [toFind, isLoading, shownRows, isMonthShown, showMonthOf, t, formatDate]);

  useEffect(() => {
    const last = highlightedIds.at(-1);
    if (!last) return;
    rowOf(last)?.scrollIntoView({ block: "center" });
    const timer = setTimeout(() => setHighlightedIds([]), HIGHLIGHT_MS);
    return () => clearTimeout(timer);
  }, [highlightedIds]);

  return { highlightedIds, handleAdded, handleClosed };
}
