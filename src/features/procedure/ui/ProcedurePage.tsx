import { useCallback, useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import type { Procedure, ProcedureStatus } from "@/bindings";
import { PageContent } from "@/features/shell";
import { logger } from "@/infra/logger";
import { ConfirmationDialog, FAB } from "@/ui/components";
import { toastService } from "@/ui/components/snackbar";
import { useFormatters } from "@/ui/format/formatters";
import * as gateway from "../api/gateway";
import { useProcedureData } from "../hooks/useProcedureData";
import { useProcedurePeriod } from "../hooks/useProcedurePeriod";
import { useProcedureWriteOff } from "../hooks/useProcedureWriteOff";
import { type MonthOfYear, useUnpaidProcedures } from "../hooks/useUnpaidProcedures";
import { useWrittenOffProcedures } from "../hooks/useWrittenOffProcedures";
import {
  awaitedOf,
  isBlockingStatus,
  isOverpaidStatus,
  isOverpaymentRefundStatus,
  markOverdueRows,
} from "../model";
import { toProcedureRow } from "../model/procedure-row.mapper";
import type { ProcedureRow } from "../model/procedure-row.types";
import { ProcedurePageHeader } from "./ProcedurePageHeader";
import { ProcedureFormModal } from "./procedure_form_modal/ProcedureFormModal";
import { ProcedureList } from "./procedure_list/ProcedureList";

const TAG = "[ProcedurePage]";

type UnpaidPeriod = { from: MonthOfYear; to: MonthOfYear };

const monthIndex = ({ month, year }: MonthOfYear) => year * 12 + month;

const isMonth = (value: unknown): value is MonthOfYear =>
  typeof value === "object" &&
  value !== null &&
  Number.isInteger((value as MonthOfYear).month) &&
  Number.isInteger((value as MonthOfYear).year);

/** #494 — the session's unpaid period, or January to this month when none is valid. */
function readUnpaidPeriod(): UnpaidPeriod {
  try {
    const saved = JSON.parse(sessionStorage.getItem("procedureUnpaidPeriod") ?? "null");
    if (isMonth(saved?.from) && isMonth(saved?.to)) return saved;
  } catch {
    // A value from another version: the default period below.
  }
  const now = new Date();
  return {
    from: { month: 1, year: now.getFullYear() },
    to: { month: now.getMonth() + 1, year: now.getFullYear() },
  };
}

export default function ProcedurePage() {
  const { t } = useTranslation("procedure");

  useEffect(() => {
    logger.info(`${TAG} Component mounted`);
  }, []);

  const { patients, funds, procedureTypes, initialRows, isLoading, error, deleteRow } =
    useProcedureData();

  const [selectedMonth, setSelectedMonth] = useState(() => {
    const saved = sessionStorage.getItem("procedureSelectedMonth");
    return saved ? parseInt(saved, 10) : new Date().getMonth() + 1;
  });
  const [selectedYear, setSelectedYear] = useState(() => {
    const saved = sessionStorage.getItem("procedureSelectedYear");
    return saved ? parseInt(saved, 10) : new Date().getFullYear();
  });
  const [rows, setRows] = useState<ProcedureRow[]>([]);
  // #494 — the unpaid list and its period, kept for the session like the month (PRO-010).
  const [unpaidOnly, setUnpaidOnly] = useState(
    () => sessionStorage.getItem("procedureUnpaidOnly") === "true",
  );
  const [unpaidPeriod, setUnpaidPeriod] = useState<UnpaidPeriod>(readUnpaidPeriod);
  // #597 — the written-off list, kept for the session too; one list at a time.
  const [writtenOffOnly, setWrittenOffOnly] = useState(
    () => sessionStorage.getItem("procedureWrittenOffOnly") === "true",
  );
  const changeUnpaidOnly = useCallback((on: boolean) => {
    setUnpaidOnly(on);
    if (on) setWrittenOffOnly(false);
  }, []);
  const changeWrittenOffOnly = useCallback((on: boolean) => {
    setWrittenOffOnly(on);
    if (on) setUnpaidOnly(false);
  }, []);
  // A first month after the last moves the other one with it: the period stays valid (PRO-333).
  const changeUnpaidPeriod = useCallback((next: UnpaidPeriod) => {
    setUnpaidPeriod((prev) => {
      if (monthIndex(next.from) <= monthIndex(next.to)) return next;
      return next.from !== prev.from
        ? { from: next.from, to: next.from }
        : { from: next.to, to: next.to };
    });
  }, []);
  const [rowsVersion, setRowsVersion] = useState(0);
  const [searchTerm, setSearchTerm] = useState("");
  const [selectedStatus, setSelectedStatus] = useState("");

  // Modal state
  const [modalMode, setModalMode] = useState<"create" | "edit" | "view" | "overpaid" | "refund">(
    "create",
  );
  const [isModalOpen, setIsModalOpen] = useState(false);
  const [editingProcedure, setEditingProcedure] = useState<ProcedureRow | null>(null);

  const [pendingDeleteId, setPendingDeleteId] = useState<string | null>(null);

  // Persist selected month/year to session storage (PRO-010)
  useEffect(() => {
    sessionStorage.setItem("procedureSelectedMonth", selectedMonth.toString());
    sessionStorage.setItem("procedureSelectedYear", selectedYear.toString());
  }, [selectedMonth, selectedYear]);

  useEffect(() => {
    sessionStorage.setItem("procedureUnpaidOnly", String(unpaidOnly));
    sessionStorage.setItem("procedureUnpaidPeriod", JSON.stringify(unpaidPeriod));
    sessionStorage.setItem("procedureWrittenOffOnly", String(writtenOffOnly));
  }, [unpaidOnly, unpaidPeriod, writtenOffOnly]);

  // Initialize rows from backend data
  useEffect(() => {
    if (!isLoading) {
      setRows(initialRows);
    }
  }, [isLoading, initialRows]);

  // Filter rows by selected period
  const { yearRange, filteredRows: periodFilteredRows } = useProcedurePeriod(
    rows,
    selectedMonth,
    selectedYear,
  );

  // #494 — the unpaid procedures of the period, read again whenever a procedure changes.
  const { unpaid, loading: unpaidLoading } = useUnpaidProcedures(
    unpaidOnly,
    unpaidPeriod,
    rowsVersion,
  );
  const unpaidRows = useMemo(() => {
    const overdue = new Set(rows.filter((row) => row.isOverdue).map((row) => row.id));
    return unpaid.map(
      (item): ProcedureRow => ({
        ...toProcedureRow(item.procedure, { patients, funds, procedureTypes }),
        awaitedAmount: item.awaited_amount / 1000,
        awaitedFrom: item.awaited_from,
        isOverdue: overdue.has(item.procedure.id),
      }),
    );
  }, [unpaid, rows, patients, funds, procedureTypes]);

  // #597 — the written-off procedures, whatever their month (PRO-344).
  const { writtenOff, loading: writtenOffLoading } = useWrittenOffProcedures(
    writtenOffOnly,
    rowsVersion,
  );
  const writtenOffRows = useMemo(
    () =>
      writtenOff.map((procedure) => toProcedureRow(procedure, { patients, funds, procedureTypes })),
    [writtenOff, patients, funds, procedureTypes],
  );

  // Apply search + status filters on top of period filter (PRO-100)
  const filteredRows = useMemo(() => {
    let result = writtenOffOnly ? writtenOffRows : unpaidOnly ? unpaidRows : periodFilteredRows;

    const term = searchTerm.trim().toLowerCase();
    if (term) {
      result = result.filter(
        (row) =>
          (row.patientName?.toLowerCase().includes(term) ?? false) ||
          (row.procedureName?.toLowerCase().includes(term) ?? false) ||
          (row.fundName?.toLowerCase().includes(term) ?? false) ||
          (row.ssn?.toLowerCase().includes(term) ?? false),
      );
    }

    if (selectedStatus) {
      result = result.filter((row) => (row.status?.toUpperCase() ?? "NONE") === selectedStatus);
    }

    return result;
  }, [
    writtenOffOnly,
    writtenOffRows,
    unpaidOnly,
    unpaidRows,
    periodFilteredRows,
    searchTerm,
    selectedStatus,
  ]);

  const openCreateModal = useCallback(() => {
    setModalMode("create");
    setEditingProcedure(null);
    setIsModalOpen(true);
  }, []);

  const handleEdit = useCallback((row: ProcedureRow) => {
    let mode: "create" | "edit" | "view" | "overpaid" | "refund" = "edit";
    if (isOverpaidStatus(row.status)) {
      mode = "overpaid";
    } else if (isOverpaymentRefundStatus(row.status)) {
      mode = "refund";
    } else if (isBlockingStatus(row.status)) {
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

  const handleCancelDelete = useCallback(() => {
    setPendingDeleteId(null);
  }, []);

  // Reload all rows from backend — used after add, update, delete and backend events (PRO-070)
  const reloadRows = useCallback(async () => {
    const result = await gateway.readAllProcedures();
    if (!result.success) {
      logger.error(TAG, "Error refreshing procedures", { error: result.error });
      toastService.show("error", t("state.reload_failed"));
      return;
    }
    const mappedRows = result.data.map((proc) =>
      toProcedureRow(proc, { patients, funds, procedureTypes }),
    );
    // PRO-310 — the overdue mark is computed over the full set, as on first load.
    setRows(markOverdueRows(mappedRows));
    setRowsVersion((version) => version + 1);
  }, [patients, funds, procedureTypes, t]);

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
  const { formatCurrency, formatDate } = useFormatters();
  const writeOffMessage = writeOff.pending
    ? t(`action.${writeOff.pending.action}.confirm`, {
        amount: formatCurrency(Math.round(awaitedOf(writeOff.pending.row) * 1000)),
        patient: writeOff.pending.row.patientName ?? "—",
        date: writeOff.pending.row.procedureDate
          ? formatDate(writeOff.pending.row.procedureDate)
          : "—",
      })
    : "";

  // Backend event: procedure updated externally (PRO-070)
  const handleProcedureUpdate = useCallback(async () => {
    logger.info(TAG, "Procedure update event received, refreshing list");
    await reloadRows();
  }, [reloadRows]);

  useEffect(() => {
    window.addEventListener("procedure_updated", handleProcedureUpdate);
    return () => window.removeEventListener("procedure_updated", handleProcedureUpdate);
  }, [handleProcedureUpdate]);

  // Convert ProcedureRow to Procedure for the edit modal
  const procedureForModal = useMemo<Procedure | null>(() => {
    if (!editingProcedure?.id) return null;
    return {
      id: editingProcedure.id,
      patient_id: editingProcedure.patientId || "",
      fund_id: editingProcedure.fundId || null,
      procedure_type_id: editingProcedure.procedureTypeId || "",
      procedure_date: editingProcedure.procedureDate || "",
      billed_amount: Math.round(editingProcedure.billedAmount * 1000),
      payment_method: (editingProcedure.paymentMethod ?? "NONE") as Procedure["payment_method"],
      // confirmed_payment_date is typed string (non-null) in Procedure bindings but is actually
      // optional — send empty string here; the hook converts "" || null before the gateway call.
      fund_reconciliation_date: editingProcedure.fundReconciliationDate ?? "",
      confirmed_payment_date: editingProcedure.confirmedPaymentDate ?? "",
      payment_status: (editingProcedure.status || "NONE") as ProcedureStatus,
      paid_amount:
        editingProcedure.paidAmount != null ? Math.round(editingProcedure.paidAmount * 1000) : null,
      written_off_on: editingProcedure.writtenOffOn,
    };
  }, [editingProcedure]);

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
        <div className="rounded-xl bg-m3-error-container p-6 text-m3-on-error-container">
          <h2 className="text-lg font-semibold mb-2">{t("error.loading")}</h2>
          <p className="text-sm">{error}</p>
        </div>
      </div>
    );
  }

  return (
    <>
      {/* Header with period selector, search and stats (PRO-010, PRO-060, PRO-100) */}
      <ProcedurePageHeader
        selectedMonth={selectedMonth}
        selectedYear={selectedYear}
        yearRange={yearRange}
        onMonthChange={setSelectedMonth}
        onYearChange={setSelectedYear}
        selectedStatus={selectedStatus}
        onStatusChange={setSelectedStatus}
        searchTerm={searchTerm}
        onSearchChange={setSearchTerm}
        rows={filteredRows}
        unpaidOnly={unpaidOnly}
        onUnpaidOnlyChange={changeUnpaidOnly}
        unpaidPeriod={unpaidPeriod}
        onUnpaidPeriodChange={changeUnpaidPeriod}
        writtenOffOnly={writtenOffOnly}
        onWrittenOffOnlyChange={changeWrittenOffOnly}
      />

      {/* Full-width procedure list (PRO-110) */}
      <PageContent>
        <ProcedureList
          rows={filteredRows}
          isFiltered={searchTerm.trim().length > 0 || selectedStatus !== ""}
          unpaid={unpaidOnly}
          writtenOff={writtenOffOnly}
          isLoading={(unpaidOnly && unpaidLoading) || (writtenOffOnly && writtenOffLoading)}
          onEdit={handleEdit}
          onDelete={handleDelete}
          onWriteOff={writeOff.ask}
        />
      </PageContent>

      {/* FAB — open create modal (PRO-110) */}
      <FAB id="fab-create-procedure" onClick={openCreateModal} label={t("action.fab_aria_label")} />

      {/* Unified create/edit modal (PRO-040, PRO-110) */}
      <ProcedureFormModal
        mode={modalMode}
        procedure={modalMode !== "create" ? procedureForModal : null}
        isOpen={isModalOpen}
        onClose={handleCloseModal}
        onSuccess={reloadRows}
      />

      {/* Delete confirmation (PRO-030) */}
      <ConfirmationDialog
        id="delete-procedure-confirmation"
        isOpen={pendingDeleteId !== null}
        onCancel={handleCancelDelete}
        onConfirm={handleConfirmDelete}
        title={t("action.delete_title")}
        message={t("action.delete.confirm")}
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
