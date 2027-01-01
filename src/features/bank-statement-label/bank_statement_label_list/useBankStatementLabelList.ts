import { useCallback, useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import type {
  BankFundLabelMapping,
  BankStatementReconciliationError,
  FundAssignment,
} from "@/bindings";
import { useCacheStore } from "@/infra/cache/store";
import { logger } from "@/infra/logger";
import { toastService } from "@/ui/components/snackbar";
import {
  deleteBankStatementLabel,
  listBankStatementLabels,
  reassignBankStatementLabel,
} from "../gateway";
import { formatLabelError, toRows } from "../shared/presenter";

const TAG = "[useBankStatementLabelList]";

type ChangeResult = { success: true } | { success: false; error: BankStatementReconciliationError };

/**
 * BAS-041–045 — loads the saved bank statement labels, and reassigns or deletes
 * one. Each change is saved at once: success confirms and reloads; a gone label
 * (BAS-044) is reported and reloads; any other failure is reported and the list
 * stays as it was.
 */
export function useBankStatementLabelList() {
  const { t } = useTranslation("bank");
  const accounts = useCacheStore((s) => s.bankAccounts);
  const funds = useCacheStore((s) => s.funds);
  const [labels, setLabels] = useState<BankFundLabelMapping[]>([]);
  const [loading, setLoading] = useState(true);
  const [loadFailed, setLoadFailed] = useState(false);

  const load = useCallback(async () => {
    try {
      const result = await listBankStatementLabels();
      if (result.success) setLabels(result.data);
      setLoadFailed(!result.success);
    } catch (err) {
      logger.error(`${TAG} List threw`, { err });
      setLoadFailed(true);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const rows = useMemo(() => toRows(labels, accounts, funds), [labels, accounts, funds]);

  const change = useCallback(
    async (call: () => Promise<ChangeResult>, successKey: string) => {
      let result: ChangeResult;
      try {
        result = await call();
      } catch (err) {
        logger.error(`${TAG} Change threw`, { err });
        toastService.show("error", t("statement_label.error.unknown"));
        return;
      }
      if (result.success) {
        toastService.show("success", t(successKey));
        await load();
        return;
      }
      // The window closes once this is done: said last, the message stays on the page.
      if (result.error.code === "LabelMappingNotFound") await load();
      toastService.show("error", t(formatLabelError(result.error).key));
    },
    [load, t],
  );

  const reassign = useCallback(
    async (id: string, assignment: FundAssignment) => {
      await change(() => reassignBankStatementLabel(id, assignment), "statement_label.reassigned");
    },
    [change],
  );

  const remove = useCallback(
    async (id: string) => {
      await change(() => deleteBankStatementLabel(id), "statement_label.deleted");
    },
    [change],
  );

  return { rows, loading, loadFailed, reassign, remove };
}
