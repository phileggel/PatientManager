import { useCallback, useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import type { ListedProcedure, Procedure } from "@/bindings";
import { PageContent } from "@/features/shell";
import { logger } from "@/infra/logger";
import { ConfirmationDialog, ErrorNotice, FAB } from "@/ui/components";
import { toastService } from "@/ui/components/snackbar";
import { useFormatters } from "@/ui/format/formatters";
import * as gateway from "../api/gateway";
import { useAddedProcedures } from "../hooks/useAddedProcedures";
import { useAddProcedureWindow } from "../hooks/useAddProcedureWindow";
import { useProcedureData } from "../hooks/useProcedureData";
import { useProcedureWriteOff } from "../hooks/useProcedureWriteOff";
import { useShownProcedures } from "../hooks/useShownProcedures";
import { isOverpaidStatus, isOverpaymentRefundStatus } from "../model";
import { toProcedureRow } from "../model/procedure-row.presenter";
import type { ProcedureRow } from "../model/procedure-row.types";
import { ProcedureRefundWindows } from "../overpayment/procedure_refund/ProcedureRefundWindows";
import { type RecordedMethod, recordablePayment, toRawProcedure } from "../shared/presenter";
import { AddProcedureModal } from "./add_procedure_modal/AddProcedureModal";
import { ProcedurePageHeader } from "./ProcedurePageHeader";
import { ProcedureFormModal } from "./procedure_form_modal/ProcedureFormModal";
import type { ProcedureFormMode } from "./procedure_form_modal/ProcedureFormModalHeader";
import { ProcedureList } from "./procedure_list/ProcedureList";
import { RecordPaymentModal } from "./record_payment_modal/RecordPaymentModal";

const TAG = "[ProcedurePage]";

export default function ProcedurePage() {
  const { t } = useTranslation("procedure");

  useEffect(() => {
    logger.info(`${TAG} Component mounted`);
  }, []);

  const { patients, funds, procedureTypes, initialLines, isLoading, error, deleteRow } =
    useProcedureData();

  const [lines, setLines] = useState<ListedProcedure[]>([]);
  const [rowsVersion, setRowsVersion] = useState(0);
  // Modal state
  const [modalMode, setModalMode] = useState<ProcedureFormMode>("edit");
  const [isModalOpen, setIsModalOpen] = useState(false);
  const [editingProcedure, setEditingProcedure] = useState<ProcedureRow | null>(null);

  const [refunding, setRefunding] = useState<{
    row: ProcedureRow;
    openWindow: "refund" | "link";
  } | null>(null);
  const [pendingDeleteId, setPendingDeleteId] = useState<string | null>(null);
  const [paying, setPaying] = useState<{ procedure: Procedure; method: RecordedMethod } | null>(
    null,
  );

  // Initialize the lines from backend data
  useEffect(() => {
    if (!isLoading) {
      setLines(initialLines);
    }
  }, [isLoading, initialLines]);

  const referenceData = useMemo(
    () => ({ patients, funds, procedureTypes }),
    [patients, funds, procedureTypes],
  );
  // A patient corrected from here is renamed in the list too (PRC-016).
  const rows = useMemo(
    () => lines.map((line) => toProcedureRow(line, referenceData)),
    [lines, referenceData],
  );
  const shown = useShownProcedures(rows, rowsVersion, referenceData);

  const { isAdding, openAddModal, closeAddModal } = useAddProcedureWindow(!isLoading && !error);

  const handleEdit = useCallback((row: ProcedureRow) => {
    let mode: ProcedureFormMode = "edit";
    if (isOverpaidStatus(row.status)) {
      mode = "overpaid";
    } else if (isOverpaymentRefundStatus(row.status)) {
      mode = "refund";
    } else if (!row.actions.can_edit) {
      mode = "view";
    }
    setModalMode(mode);
    setEditingProcedure(row);
    setIsModalOpen(true);
  }, []);

  const handleCloseModal = useCallback(() => {
    setIsModalOpen(false);
    setEditingProcedure(null);
  }, []);

  const handleDelete = useCallback((id: string) => {
    setPendingDeleteId(id);
  }, []);

  // PRC-019 — as it is recorded.
  const handleRecordPayment = useCallback(({ procedure }: ProcedureRow) => {
    const { payment_status, expected_payment_method, billed_amount } = procedure;
    const method = recordablePayment(payment_status, expected_payment_method, billed_amount);
    if (method) setPaying({ procedure, method });
  }, []);

  const handleCancelDelete = useCallback(() => {
    setPendingDeleteId(null);
  }, []);

  // Reload all rows from backend — used after add, update, delete and backend events (PRO-070)
  const reloadRows = useCallback(async () => {
    const result = await gateway.readAllProcedures();
    if (!result.success) {
      logger.error(TAG, "Error refreshing procedures", { error: result.error });
      toastService.showSilently("error", t("state.reload_failed"));
      return false;
    }
    setLines(result.data);
    setRowsVersion((version) => version + 1);
    return true;
  }, [t]);

  const { highlightedIds, handleAdded, handleClosed } = useAddedProcedures(shown, reloadRows);
  const handleCloseAddModal = useCallback(
    (isJustAdded: boolean) => {
      closeAddModal();
      void handleClosed(isJustAdded);
    },
    [closeAddModal, handleClosed],
  );

  const handleConfirmDelete = useCallback(async () => {
    if (!pendingDeleteId) return;
    try {
      await deleteRow(pendingDeleteId);
      toastService.show("success", t("state.deleted"));
      await reloadRows();
    } catch (err) {
      logger.error(TAG, "Error deleting procedure", { error: err });
      toastService.show("error", t("error.delete_failed"));
    } finally {
      setPendingDeleteId(null);
    }
  }, [pendingDeleteId, deleteRow, reloadRows, t]);

  // #597 — the write-off of a row and its undo, confirmed first.
  const writeOff = useProcedureWriteOff(reloadRows);
  const { formatEuros, formatDate } = useFormatters();
  const writeOffMessage = writeOff.pending
    ? t(`action.${writeOff.pending.action}.confirm`, {
        amount: formatEuros(writeOff.pending.row.awaitedAmount),
        patient: writeOff.pending.row.patientName ?? "—",
        date: writeOff.pending.row.procedureDate
          ? formatDate(writeOff.pending.row.procedureDate)
          : "—",
      })
    : "";

  // PRC-044 — its own cash payment goes with it.
  const pendingDelete = rows.find((row) => row.id === pendingDeleteId);
  const deleteMessage = pendingDelete?.isPaidByOwnCash
    ? t("action.delete.confirm_with_cash", { amount: formatEuros(pendingDelete.billedAmount) })
    : t("action.delete.confirm");

  // Backend event: procedure updated externally (PRO-070)
  const handleProcedureUpdate = useCallback(async () => {
    logger.info(TAG, "Procedure update event received, refreshing list");
    await reloadRows();
  }, [reloadRows]);

  useEffect(() => {
    window.addEventListener("procedure_updated", handleProcedureUpdate);
    return () => window.removeEventListener("procedure_updated", handleProcedureUpdate);
  }, [handleProcedureUpdate]);

  if (isLoading) {
    return (
      <div className="flex flex-1 min-h-0 items-center justify-center bg-m3-surface">
        <div className="flex flex-col items-center gap-3">
          <div className="w-8 h-8 rounded-full border-2 border-m3-primary border-t-transparent animate-spin" />
          <p className="text-sm text-m3-on-surface-variant">{t("state.loading")}</p>
        </div>
      </div>
    );
  }

  if (error) {
    return (
      <div className="flex flex-1 min-h-0 items-center justify-center bg-m3-surface">
        <ErrorNotice id="procedure-page-error" variant="page" title={t("error.loading")}>
          {error}
        </ErrorNotice>
      </div>
    );
  }

  return (
    <>
      {/* Header with period selector, search and stats (PRO-010, PRO-060, PRO-100) */}
      <ProcedurePageHeader {...shown.filters} rows={shown.shownRows} />

      {/* Full-width procedure list (PRO-110) */}
      <PageContent>
        <ProcedureList
          rows={shown.shownRows}
          highlightedIds={highlightedIds}
          isFiltered={shown.isFiltered}
          unpaid={shown.unpaidOnly}
          writtenOff={shown.writtenOffOnly}
          isLoading={shown.isLoading}
          onEdit={handleEdit}
          onDelete={handleDelete}
          onRecordPayment={handleRecordPayment}
          onRefund={(row, openWindow) => setRefunding({ row, openWindow })}
          onWriteOff={writeOff.ask}
        />
      </PageContent>

      {/* FAB — adds procedures (PRO-110) */}
      <FAB id="fab-create-procedure" onClick={openAddModal} label={t("action.fab_aria_label")} />
      {isAdding && <AddProcedureModal onAdded={handleAdded} onClose={handleCloseAddModal} />}

      {/* Edits or views a procedure (PRC-014, PRO-110) */}
      <ProcedureFormModal
        mode={modalMode}
        procedure={editingProcedure?.procedure}
        payment={editingProcedure?.payment}
        isPaidByOwnCash={editingProcedure?.isPaidByOwnCash}
        actions={editingProcedure?.actions}
        isOpen={isModalOpen}
        onClose={handleCloseModal}
        onSuccess={reloadRows}
      />

      {/* A payment asked from a row (PRC-019) */}
      {paying && (
        <RecordPaymentModal
          procedure={toRawProcedure(paying.procedure)}
          method={paying.method}
          onCancel={() => setPaying(null)}
          onRecorded={() => {
            setPaying(null);
            void reloadRows();
          }}
        />
      )}

      {/* A refund asked from a row (REF-010, REF-250) */}
      {refunding && (
        <ProcedureRefundWindows
          refund={{
            openWindow: refunding.openWindow,
            closeWindow: () => setRefunding(null),
            handleDone: () => {
              setRefunding(null);
              void reloadRows();
            },
          }}
          procedure={refunding.row.procedure}
          patient={patients.find((patient) => patient.id === refunding.row.patientId)}
        />
      )}

      {/* Delete confirmation (PRO-030) */}
      <ConfirmationDialog
        id="delete-procedure-confirmation"
        isOpen={pendingDeleteId !== null}
        onCancel={handleCancelDelete}
        onConfirm={handleConfirmDelete}
        title={t("action.delete_title")}
        message={deleteMessage}
        confirmLabel={t("action.delete.confirm_label")}
        cancelLabel={t("action.delete.cancel_label")}
        variant="danger"
      />

      {/* Write-off and its undo (PRO-340, PRO-341) */}
      <ConfirmationDialog
        id="procedure-write-off-dialog"
        isOpen={writeOff.pending !== null}
        onCancel={writeOff.cancel}
        onConfirm={writeOff.confirm}
        closeOnConfirm={false}
        title={writeOff.pending ? t(`action.${writeOff.pending.action}.confirm_title`) : ""}
        message={writeOffMessage}
        confirmLabel={writeOff.pending ? t(`action.${writeOff.pending.action}.confirm_label`) : ""}
        cancelLabel={writeOff.pending ? t(`action.${writeOff.pending.action}.cancel_label`) : ""}
      />
    </>
  );
}
