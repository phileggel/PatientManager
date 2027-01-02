import { type ReactNode, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import type { BankEntry } from "@/bindings";
import { logger } from "@/infra/logger";
import {
  CompactSelectField,
  ConfirmationDialog,
  ErrorNotice,
  FAB,
  ManagerHeader,
} from "@/ui/components";
import { toastService } from "@/ui/components/snackbar";
import { AddBankTransferModal } from "./add_bank_transfer_form/AddBankTransferModal";
import { BankTransferList } from "./bank_transfer_list/BankTransferList";
import { EditBankTransferModal } from "./edit_bank_transfer_modal/EditBankTransferModal";
import { formatBankManualMatchError } from "./shared/errorPresenter";
import type { BankEntryKind } from "./shared/presenter";
import { useBankEntryManager } from "./useBankEntryManager";
import { useBankTransferOperations } from "./useBankTransferOperations";

interface BankEntryManagerProps {
  kind: BankEntryKind;
  /** The control that switches to another view of the page. */
  viewSwitch?: ReactNode;
  /** The other view, shown in place of the entries, which keep their search (DPY-014). */
  otherView?: {
    count: number;
    searchTerm: string;
    onSearchChange: (value: string) => void;
    searchPlaceholder: string;
    content: ReactNode;
  };
}

/**
 * #642 — the entries recorded, direct payments or fund wires, built like the procedure type
 * page: a full-width list, a row's pencil the window in edit mode, its bin a confirmed
 * delete (R5). A (+) records a fund wire; a direct payment is recorded from what awaits one.
 */
export function BankEntryManager({ kind, viewSwitch, otherView }: BankEntryManagerProps) {
  const { t } = useTranslation("bank");
  const [searchTerm, setSearchTerm] = useState("");
  const { isLoading, error, deleteTransfer } = useBankTransferOperations(kind);
  // The filter belongs to the page it was set on: another kind starts unfiltered.
  const [wireFilter, setWireFilter] = useState({ kind, noGroupOnly: false });
  const noGroupOnly = wireFilter.kind === kind && wireFilter.noGroupOnly;
  const setNoGroupOnly = (on: boolean) => setWireFilter({ kind, noGroupOnly: on });
  const {
    entries,
    count,
    settledGroupCounts,
    loading: entriesLoading,
    loadFailed,
  } = useBankEntryManager(kind, searchTerm, noGroupOnly);
  const [isAddOpen, setIsAddOpen] = useState(false);
  const [editing, setEditing] = useState<BankEntry | null>(null);
  const [toDelete, setToDelete] = useState<BankEntry | null>(null);
  const idBase = kind === "fund" ? "fund-wire" : "direct-payment";

  useEffect(() => {
    logger.info("[BankEntryManager] Page mounted", { kind });
  }, [kind]);

  const handleDeleteConfirm = async () => {
    if (!toDelete) return;
    const entry = toDelete;
    setToDelete(null);
    try {
      const result = await deleteTransfer(entry.id);
      if (result.success) {
        toastService.show("success", t(`transfer.${kind}.deleted`));
      } else {
        const { key, params } = formatBankManualMatchError(result.error);
        toastService.show("error", t(key, params));
      }
    } catch (err) {
      logger.error("[BankEntryManager] Exception deleting entry", { error: err });
      toastService.show("error", t("transfer.error_unknown"));
    }
  };

  return (
    <div className="flex flex-col h-full w-full relative">
      <ManagerHeader
        searchId={`${idBase}-search`}
        title={t(`transfer.${kind}.title`)}
        count={otherView?.count ?? count}
        searchTerm={otherView?.searchTerm ?? searchTerm}
        onSearchChange={otherView?.onSearchChange ?? setSearchTerm}
        searchPlaceholder={otherView?.searchPlaceholder ?? t(`transfer.${kind}.search_placeholder`)}
        filter={
          viewSwitch ??
          (kind === "fund" && (
            <CompactSelectField
              id={`${idBase}-filter`}
              aria-label={t("transfer.fund.filter.label")}
              value={noGroupOnly ? "none" : ""}
              onChange={(e) => setNoGroupOnly(e.target.value === "none")}
            >
              <option value="">{t("transfer.fund.filter.all")}</option>
              <option value="none">{t("transfer.fund.filter.none")}</option>
            </CompactSelectField>
          ))
        }
      />
      {otherView?.content ?? (
        <div className="flex-1 overflow-auto flex flex-col">
          <BankTransferList
            kind={kind}
            transfers={entries}
            settledGroupCounts={kind === "fund" ? settledGroupCounts : undefined}
            isFiltered={noGroupOnly || searchTerm.trim() !== ""}
            loading={isLoading || entriesLoading}
            loadFailed={loadFailed}
            onEdit={setEditing}
            onDelete={setToDelete}
          />
          {error && (
            <ErrorNotice id={`${idBase}-error`} className="mt-4">
              {error}
            </ErrorNotice>
          )}
        </div>
      )}

      {kind === "fund" && (
        <>
          <FAB
            id="fab-create-fund-wire"
            onClick={() => setIsAddOpen(true)}
            label={t("transfer.fund.add_title")}
          />
          <AddBankTransferModal isOpen={isAddOpen} onClose={() => setIsAddOpen(false)} />
        </>
      )}
      <EditBankTransferModal transfer={editing} onClose={() => setEditing(null)} />

      <ConfirmationDialog
        id={`delete-${idBase}-confirmation`}
        isOpen={toDelete !== null}
        title={t(`transfer.${kind}.delete_title`)}
        message={t(`transfer.${kind}.delete_message`)}
        confirmLabel={t("transfer.delete.confirm")}
        cancelLabel={t("transfer.delete.cancel")}
        variant="danger"
        onConfirm={handleDeleteConfirm}
        onCancel={() => setToDelete(null)}
      />
    </div>
  );
}
