/**
 * FundList - Fund Data Table with CRUD Actions
 *
 * - Data: useFundList (reads store, applies toRow() transformation)
 * - Sorting/filtering: useSortFundList
 * - Delete: confirmation dialog, calls deleteFund service
 * - Edit: double-click or Edit button opens EditFundModal
 * - Updates: event-driven from useCacheSync
 */

import { Pen, Trash } from "lucide-react";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import type { Fund } from "@/bindings";
import { logger } from "@/infra/logger";
import { ConfirmationDialog, IconButton, SortIcon } from "@/ui/components";
import { toastService } from "@/ui/components/snackbar";
import { EditFundModal } from "../edit_fund_modal/EditFundModal";
import type { FundRow } from "../shared/types";
import { useFundList } from "./useFundList";
import { useSortFundList } from "./useSortFundList";

interface FundListProps {
  searchTerm: string;
}

export function FundList({ searchTerm }: FundListProps) {
  const { t } = useTranslation("fund");
  const { t: tc } = useTranslation("common");
  const { fundRows, funds, loading, deleteFund } = useFundList();

  useEffect(() => {
    logger.info("[FundList] Component mounted");
  }, []);
  const [lastClickedId, setLastClickedId] = useState<string | null>(null);
  const [lastClickTime, setLastClickTime] = useState<number>(0);
  const { sortedAndFilteredFunds, sortConfig, handleSort } = useSortFundList(fundRows, searchTerm);

  // Modals
  const [deleteData, setDeleteData] = useState<{ id: string; name: string } | null>(null);
  const [editData, setEditData] = useState<Fund | null>(null);

  const handleRowClick = (fundId: string | undefined) => {
    if (!fundId) return;

    const now = Date.now();
    const isDoubleClick = lastClickedId === fundId && now - lastClickTime < 300;

    setLastClickedId(fundId);
    setLastClickTime(now);

    if (isDoubleClick) {
      const fundObject = funds.find((f) => f.id === fundId);
      if (fundObject) {
        setEditData(fundObject);
      }
    }
  };

  return (
    <div id="fund-list" className="m3-table-container flex-1">
      <table className="w-full border-collapse">
        <thead className="sticky top-0 bg-m3-surface-container z-10">
          <tr>
            <th className="m3-th" onClick={() => handleSort("fundIdentifier")}>
              <div className="flex items-center">
                {t("list.identifier")}{" "}
                <SortIcon
                  active={sortConfig.key === "fundIdentifier"}
                  direction={sortConfig.direction}
                />
              </div>
            </th>
            <th className="m3-th text-right" onClick={() => handleSort("fundName")}>
              <div className="flex items-center justify-end">
                {t("list.name")}{" "}
                <SortIcon active={sortConfig.key === "fundName"} direction={sortConfig.direction} />
              </div>
            </th>
            <th className="m3-th text-right">{tc("table.actions")}</th>
          </tr>
        </thead>
        <tbody>
          {loading ? (
            <tr>
              <td colSpan={3} className="m3-td text-center py-12">
                <span className="text-m3-on-surface-variant animate-pulse">
                  {t("list.loading")}
                </span>
              </td>
            </tr>
          ) : sortedAndFilteredFunds.length === 0 ? (
            <tr>
              <td colSpan={3} className="m3-td text-center py-12 text-m3-on-surface-variant">
                {t("list.no_data")}
              </td>
            </tr>
          ) : (
            sortedAndFilteredFunds.map((fund: FundRow) => {
              const fundObject = funds.find((f) => f.id === fund.id);
              return (
                <tr
                  key={fund.rowId}
                  onClick={() => handleRowClick(fund.id)}
                  className="m3-tr cursor-pointer select-none"
                  title={tc("table.double_click_to_edit")}
                >
                  <td className="m3-td font-medium text-m3-on-surface">{fund.fundIdentifier}</td>
                  <td className="m3-td text-m3-on-surface">{fund.fundName}</td>
                  <td className="m3-td text-right">
                    <div className="flex items-center justify-end gap-1">
                      <IconButton
                        id={`fund-edit-${fund.id}`}
                        variant="ghost"
                        size="sm"
                        shape="round"
                        aria-label={t("action.edit_aria_label", { name: fund.fundName || "" })}
                        icon={<Pen size={16} />}
                        onClick={(e) => {
                          e.stopPropagation();
                          if (fundObject) setEditData(fundObject);
                        }}
                      />
                      <IconButton
                        id={`fund-delete-${fund.id}`}
                        variant="danger"
                        size="sm"
                        shape="round"
                        aria-label={t("action.delete_aria_label", { name: fund.fundName || "" })}
                        icon={<Trash size={16} />}
                        onClick={(e) => {
                          e.stopPropagation();
                          if (fund.id && fund.fundName)
                            setDeleteData({ id: fund.id, name: fund.fundName });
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

      {/* Edit Fund Modal */}
      <EditFundModal isOpen={!!editData} onClose={() => setEditData(null)} fund={editData} />

      {/* Delete Confirmation Dialog */}
      <ConfirmationDialog
        id="delete-fund-confirmation"
        isOpen={!!deleteData}
        onCancel={() => setDeleteData(null)}
        onConfirm={async () => {
          if (deleteData) {
            try {
              await deleteFund(deleteData.id);
              setDeleteData(null);
              toastService.show("success", t("action.delete.success", { name: deleteData.name }));
            } catch (error) {
              logger.error("Delete fund failed", { error, fundId: deleteData.id });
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
        message={t("action.delete.message", { name: deleteData?.name })}
        confirmLabel={t("action.delete.confirm")}
        cancelLabel={tc("action.cancel")}
        variant="danger"
      />
    </div>
  );
}
