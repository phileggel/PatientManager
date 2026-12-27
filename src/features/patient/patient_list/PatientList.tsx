/**
 * PatientList - Patient Data Table with CRUD Actions
 *
 * - Data: usePatientList (reads store, applies toRow() transformation)
 * - Sorting/filtering: useSortPatientList
 * - Delete: confirmation dialog, calls deletePatient service
 * - Edit: double-click or Edit button opens EditPatientModal
 * - Updates: event-driven from useCacheSync
 */

import { Pen, Trash } from "lucide-react";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import type { Patient } from "@/bindings";
import { logger } from "@/infra/logger";
import { ConfirmationDialog, IconButton, SortIcon } from "@/ui/components";
import { toastService } from "@/ui/components/snackbar";
import { EditPatientModal } from "../edit_patient_modal/EditPatientModal";
import type { PatientRow } from "../shared/types";
import { usePatientList } from "./usePatientList";
import { useSortPatientList } from "./useSortPatientList";

interface PatientListProps {
  searchTerm: string;
}

export function PatientList({ searchTerm }: PatientListProps) {
  const { t } = useTranslation("patient");
  const { t: tc } = useTranslation("common");
  const { patientRows, patients, loading, deletePatient } = usePatientList();

  useEffect(() => {
    logger.info("[PatientList] Component mounted");
  }, []);

  const [lastClickedId, setLastClickedId] = useState<string | null>(null);
  const [lastClickTime, setLastClickTime] = useState<number>(0);
  const { sortedAndFilteredPatients, sortConfig, handleSort } = useSortPatientList(
    patientRows,
    searchTerm,
  );

  // Modals
  const [deleteData, setDeleteData] = useState<{ id: string; name: string | null } | null>(null);
  const [editData, setEditData] = useState<Patient | null>(null);

  const handleRowClick = (patientId: string | undefined) => {
    if (!patientId) return;

    const now = Date.now();
    const isDoubleClick = lastClickedId === patientId && now - lastClickTime < 300;

    setLastClickedId(patientId);
    setLastClickTime(now);

    if (isDoubleClick) {
      const patientObject = patients.find((p) => p.id === patientId);
      if (patientObject) {
        setEditData(patientObject);
      }
    }
  };

  return (
    <div id="patient-list" className="m3-table-container flex-1">
      <table className="w-full border-collapse">
        <thead className="sticky top-0 bg-m3-surface-container z-10">
          <tr>
            <th className="m3-th" onClick={() => handleSort("name")}>
              <div className="flex items-center">
                {t("list.name")}{" "}
                <SortIcon active={sortConfig.key === "name"} direction={sortConfig.direction} />
              </div>
            </th>
            <th className="m3-th text-right" onClick={() => handleSort("ssn")}>
              <div className="flex items-center justify-end">
                {t("list.ssn")}{" "}
                <SortIcon active={sortConfig.key === "ssn"} direction={sortConfig.direction} />
              </div>
            </th>
            <th className="m3-th text-right" onClick={() => handleSort("latestFund")}>
              <div className="flex items-center justify-end">
                {t("list.latest_fund")}{" "}
                <SortIcon
                  active={sortConfig.key === "latestFund"}
                  direction={sortConfig.direction}
                />
              </div>
            </th>
            <th className="m3-th text-right" onClick={() => handleSort("latestDate")}>
              <div className="flex items-center justify-end">
                {t("list.latest_date")}{" "}
                <SortIcon
                  active={sortConfig.key === "latestDate"}
                  direction={sortConfig.direction}
                />
              </div>
            </th>
            <th className="m3-th text-right">{tc("table.actions")}</th>
          </tr>
        </thead>
        <tbody>
          {loading ? (
            <tr>
              <td colSpan={5} className="m3-td text-center py-12">
                <span className="text-m3-on-surface-variant animate-pulse">
                  {t("list.loading")}
                </span>
              </td>
            </tr>
          ) : sortedAndFilteredPatients.length === 0 ? (
            <tr>
              <td colSpan={5} className="m3-td text-center py-12 text-m3-on-surface-variant">
                {t("list.no_data")}
              </td>
            </tr>
          ) : (
            sortedAndFilteredPatients.map((patient: PatientRow) => {
              const patientObject = patients.find((p) => p.id === patient.id);
              return (
                <tr
                  key={patient.rowId}
                  onClick={() => handleRowClick(patient.id)}
                  className="m3-tr cursor-pointer select-none"
                  title={tc("table.double_click_to_edit")}
                >
                  <td className="m3-td font-medium text-m3-on-surface">{patient.name || "-"}</td>
                  <td className="m3-td text-m3-on-surface font-mono">{patient.ssn || "-"}</td>
                  <td className="m3-td text-m3-on-surface">{patient.latestFund || "-"}</td>
                  <td className="m3-td text-m3-on-surface">{patient.latestDate || "-"}</td>
                  <td className="m3-td text-right">
                    <div className="flex items-center justify-end gap-1">
                      <IconButton
                        id={`patient-edit-${patient.id}`}
                        variant="ghost"
                        size="sm"
                        shape="round"
                        aria-label={
                          patient.name
                            ? t("action.edit_aria_label", { name: patient.name })
                            : t("action.edit_aria_label_unnamed")
                        }
                        icon={<Pen size={16} />}
                        onClick={(e) => {
                          e.stopPropagation();
                          if (patientObject) setEditData(patientObject);
                        }}
                      />
                      <IconButton
                        id={`patient-delete-${patient.id}`}
                        variant="danger"
                        size="sm"
                        shape="round"
                        aria-label={
                          patient.name
                            ? t("action.delete_aria_label", { name: patient.name })
                            : t("action.delete_aria_label_unnamed")
                        }
                        icon={<Trash size={16} />}
                        onClick={(e) => {
                          e.stopPropagation();
                          if (patient.id)
                            setDeleteData({ id: patient.id, name: patient.name || null });
                        }}
                      />
                    </div>
                  </td>
                </tr>
              );
            })
          )}
        </tbody>
      </table>

      {/* Edit Patient Modal */}
      <EditPatientModal isOpen={!!editData} onClose={() => setEditData(null)} patient={editData} />

      {/* Delete Confirmation Dialog */}
      <ConfirmationDialog
        id="delete-patient-confirmation"
        isOpen={!!deleteData}
        onCancel={() => setDeleteData(null)}
        onConfirm={async () => {
          if (deleteData) {
            try {
              await deletePatient(deleteData.id);
              setDeleteData(null);
              toastService.show(
                "success",
                deleteData.name
                  ? t("action.delete.success", { name: deleteData.name })
                  : t("action.delete.success_unnamed"),
              );
            } catch (error) {
              logger.error("Delete patient failed", { error, patientId: deleteData.id });
              toastService.show(
                "error",
                t("action.delete.error", {
                  error: error instanceof Error ? error.message : String(error),
                }),
              );
            }
          }
        }}
        title={t("action.delete.title")}
        message={
          deleteData?.name
            ? t("action.delete.message", { name: deleteData.name })
            : t("action.delete.message_unnamed")
        }
        confirmLabel={t("action.delete.confirm")}
        cancelLabel={tc("action.cancel")}
        variant="danger"
      />
    </div>
  );
}
