import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import type { BankEntry, FundWireSettlement } from "@/bindings";
import { logger } from "@/infra/logger";
import { toastService } from "@/ui/components/snackbar";
import { useFormatters } from "@/ui/format/formatters";
import { getFundWires } from "./gateway";
import { formatBankManualMatchError } from "./shared/errorPresenter";
import { type BankEntryKind, paymentMethodKey } from "./shared/presenter";
import { useBankTransferController } from "./useBankTransferController";

const withoutSpaces = (text: string) => text.replace(/\s/g, "");

/**
 * #642 — the entries one page lists (direct payments or fund wires), narrowed by its
 * search on what a row shows: the date, the amount, the method or the account.
 * #733 — the fund wires come with the groups each settles (BSM-060), read again
 * whenever the entries change; `noGroupOnly` keeps the wires that settle none.
 */
export function useBankEntryManager(kind: BankEntryKind, searchTerm: string, noGroupOnly = false) {
  const { t } = useTranslation("bank");
  const { formatCurrency, formatDate } = useFormatters();
  const { transfers, error } = useBankTransferController();
  const [fundWires, setFundWires] = useState<FundWireSettlement[]>([]);
  const [fundWiresRead, setFundWiresRead] = useState(false);
  const [fundWiresFailed, setFundWiresFailed] = useState(false);

  // `transfers` holds no wire, but it is read again on every `banktransfer_updated`, a wire's
  // included: its new array is what tells this effect to read the wires again.
  // biome-ignore lint/correctness/useExhaustiveDependencies: `transfers` is the signal above
  useEffect(() => {
    if (kind !== "fund") return;
    logger.debug("[useBankEntryManager] reading fund wires");
    let cancelled = false;
    void getFundWires().then((result) => {
      if (cancelled) return;
      setFundWiresRead(true);
      setFundWiresFailed(!result.success);
      if (result.success) setFundWires(result.data);
      else {
        logger.error("[useBankEntryManager] fund wires not read", { code: result.error.code });
        const { key, params } = formatBankManualMatchError(result.error);
        toastService.showSilently("error", t(key, params));
      }
    });
    return () => {
      cancelled = true;
    };
  }, [kind, transfers, t]);

  const settledGroupCounts = useMemo(
    () => new Map(fundWires.map((w) => [w.wire.id, w.settled_group_count])),
    [fundWires],
  );

  const entries = useMemo(() => {
    const own: BankEntry[] =
      kind === "fund"
        ? fundWires.filter((w) => !noGroupOnly || w.settled_group_count === 0).map((w) => w.wire)
        : transfers;
    const term = searchTerm.trim().toLowerCase();
    if (!term) return own;
    // #1174 — the spaces of an amount are non-breaking, and may be left out when typing one.
    const amountTyped = withoutSpaces(term);
    return own.filter((entry) => {
      const methodKey = paymentMethodKey(entry.transfer_type);
      const shown = [
        formatDate(entry.transfer_date),
        formatCurrency(entry.amount),
        kind === "fund" ? entry.bank_account.name : methodKey ? t(methodKey) : "",
      ];
      return (
        shown.join(" ").toLowerCase().includes(term) ||
        withoutSpaces(formatCurrency(entry.amount)).includes(amountTyped)
      );
    });
  }, [transfers, fundWires, kind, noGroupOnly, searchTerm, formatDate, formatCurrency, t]);

  // The fund page waits for its first read rather than showing an empty list.
  const loading = kind === "fund" && !fundWiresRead;

  // #869 — nothing to list because nothing was read; entries already listed stay.
  const loadFailed =
    kind === "fund"
      ? fundWiresFailed && fundWires.length === 0
      : error !== null && transfers.length === 0;

  return { entries, count: entries.length, settledGroupCounts, loading, loadFailed };
}
