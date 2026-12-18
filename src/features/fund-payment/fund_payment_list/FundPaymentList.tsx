/**
 * FundPaymentList - Payment Group Data Table with CRUD Actions
 *
 * - Data: useFundPaymentList (reads groups, applies toRow() transformation)
 * - Sorting/filtering: useSortFundPaymentList
 * - Delete: confirmation dialog (handled in Manager)
 * - Edit: double-click or Edit button opens EditFundPaymentModal
 */

import { Eye, Lock, Search, SquarePen, Trash } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { FundPaymentGroup } from "@/bindings";
import { logger } from "@/infra/logger";
import {
  CompactSelectField,
  ConfirmationDialog,
  IconButton,
  SortIcon,
  Tag,
  type TagTone,
} from "@/ui/components";
import { useFormatters } from "@/ui/format/formatters";
import { EditFundPaymentModal } from "../edit_fund_payment_modal/EditFundPaymentModal";
import type { FundPaymentReceipt, FundPaymentRow } from "../shared/types";
import { useFundPaymentList } from "./useFundPaymentList";
import { useSortFundPaymentList } from "./useSortFundPaymentList";

/** #733 — the colour of each receipt state (#692): done, needs action, set aside. */
const RECEIPT_TONE: Record<FundPaymentReceipt, TagTone> = {
  received: "done",
  pending: "action",
  refund: "aside",
};

export function FundPaymentList() {
  const { t } = useTranslation("fund-payment");
  const { t: tc } = useTranslation("common");
  const { formatCurrency, formatDate } = useFormatters();
  const { fundPaymentRows, groups, loading, deleteGroup } = useFundPaymentList();
  const [searchTerm, setSearchTerm] = useState("");
  const [pendingOnly, setPendingOnly] = useState(false);

  useEffect(() => {
    logger.info("[FundPaymentList] Component mounted");
  }, []);

  const [lastClickedId, setLastClickedId] = useState<string | null>(null);
  const [lastClickTime, setLastClickTime] = useState<number>(0);
  const { sortedAndFilteredGroups, sortConfig, handleSort } = useSortFundPaymentList(
    fundPaymentRows,
    searchTerm,
    pendingOnly,
  );

  const [editingPayment, setEditingPayment] = useState<FundPaymentGroup | null>(null);
  const [isEditingReadOnly, setIsEditingReadOnly] = useState(false);
  const [deleteData, setDeleteData] = useState<{ id: string; fundName: string } | null>(null);
  // #831: the dialog stays open while the delete runs; a second confirm sends nothing.
  const deleting = useRef(false);

  const openModal = (group: FundPaymentGroup, readOnly: boolean) => {
    setEditingPayment(group);
    setIsEditingReadOnly(readOnly);
  };

  const closeModal = () => {
    setEditingPayment(null);
    setIsEditingReadOnly(false);
  };

  const handleRowClick = (groupId: string, isLocked: boolean) => {
    const now = Date.now();
    const isDoubleClick = lastClickedId === groupId && now - lastClickTime < 300;

    setLastClickedId(groupId);
    setLastClickTime(now);

    if (isDoubleClick) {
      const groupObject = groups.find((g) => g.id === groupId);
      if (groupObject) openModal(groupObject, isLocked);
    }
  };

  return (
    <div className="flex flex-col flex-1 min-h-0">
      <div className="flex items-center justify-between p-6">
        <h2 className="text-xl font-semibold text-m3-on-surface">
          {t("list.title", { count: sortedAndFilteredGroups.length })}
        </h2>
        <div className="flex items-center gap-4">
          <CompactSelectField
            id="fund-payment-receipt-filter"
            aria-label={t("list.filter.label")}
            value={pendingOnly ? "pending" : ""}
            onChange={(e) => setPendingOnly(e.target.value === "pending")}
          >
            <option value="">{t("list.filter.all")}</option>
            <option value="pending">{t("list.filter.pending")}</option>
          </CompactSelectField>
          <div className="relative w-72">
            <Search
              className="absolute left-3 top-1/2 -translate-y-1/2 text-neutral-60"
              size={18}
            />
            <input
              id="fund-payment-search"
              type="text"
              aria-label={t("list.search_placeholder")}
              placeholder={t("list.search_placeholder")}
              value={searchTerm}
              onChange={(e) => setSearchTerm(e.target.value)}
              className="m3-input pl-10 w-full"
            />
          </div>
        </div>
      </div>

      <div className="m3-table-container flex-1">
        <table className="w-full border-collapse">
          <thead className="sticky top-0 bg-m3-surface-container z-10">
            <tr>
              <th className="m3-th" onClick={() => handleSort("fundName")}>
                <div className="flex items-center">
                  {t("list.columns.fund")}{" "}
                  <SortIcon
                    active={sortConfig.key === "fundName"}
                    direction={sortConfig.direction}
                  />
                </div>
              </th>
              <th className="m3-th" onClick={() => handleSort("paymentDate")}>
                <div className="flex items-center">
                  {t("list.columns.care_period")}{" "}
                  <SortIcon
                    active={sortConfig.key === "paymentDate"}
                    direction={sortConfig.direction}
                  />
                </div>
              </th>
              <th className="m3-th text-right" onClick={() => handleSort("totalAmount")}>
                <div className="flex items-center justify-end">
                  {t("list.columns.amount")}{" "}
                  <SortIcon
                    active={sortConfig.key === "totalAmount"}
                    direction={sortConfig.direction}
                  />
                </div>
              </th>
              <th className="m3-th text-right" onClick={() => handleSort("procedureCount")}>
                <div className="flex items-center justify-end">
                  {t("list.columns.procedures")}{" "}
                  <SortIcon
                    active={sortConfig.key === "procedureCount"}
                    direction={sortConfig.direction}
                  />
                </div>
              </th>
              <th className="m3-th">{t("list.columns.wire")}</th>
              <th className="m3-th text-right">{t("list.columns.actions")}</th>
            </tr>
          </thead>
          <tbody>
            {loading ? (
              <tr>
                <td colSpan={6} className="m3-td text-center py-12">
                  <span className="text-m3-on-surface-variant animate-pulse">
                    {t("list.loading")}
                  </span>
                </td>
              </tr>
            ) : sortedAndFilteredGroups.length === 0 ? (
              <tr>
                <td colSpan={6} className="m3-td text-center py-12 text-m3-on-surface-variant">
                  {pendingOnly || searchTerm.trim() ? t("list.no_match") : t("list.empty")}
                </td>
              </tr>
            ) : (
              sortedAndFilteredGroups.map((group: FundPaymentRow) => {
                const groupObject = groups.find((g) => g.id === group.id);
                return (
                  <tr
                    key={group.rowId}
                    onClick={() => handleRowClick(group.id, group.isLocked)}
                    className="m3-tr select-none cursor-pointer"
                    title={group.isLocked ? t("list.locked_hint") : t("list.row_edit_hint")}
                  >
                    <td className="m3-td font-medium text-m3-on-surface">
                      <div className="flex items-center gap-2">
                        {group.isLocked && (
                          <Lock size={14} className="text-m3-on-surface-variant shrink-0" />
                        )}
                        {group.fundName}
                      </div>
                    </td>
                    <td className="m3-td text-m3-on-surface-variant font-mono text-sm">
                      {(() => {
                        const start = group.procedureStartDate;
                        const end = group.procedureEndDate;
                        if (!start || !end) return t("list.columns.care_period_unavailable");
                        if (start === end) return formatDate(start);
                        return t("list.columns.care_period_range", {
                          start: formatDate(start),
                          end: formatDate(end),
                        });
                      })()}
                    </td>
                    <td className="m3-td text-m3-on-surface font-semibold text-right">
                      {formatCurrency(group.totalAmount)}
                    </td>
                    <td className="m3-td text-m3-on-surface text-right">{group.procedureCount}</td>
                    <td className="m3-td">
                      <Tag
                        id={`fund-payment-receipt-${group.id}`}
                        tone={RECEIPT_TONE[group.receipt]}
                        className="w-32"
                      >
                        {t(`list.receipt.${group.receipt}`)}
                      </Tag>
                    </td>
                    <td className="m3-td text-right">
                      <div className="flex items-center justify-end gap-1">
                        <IconButton
                          id={`fund-payment-edit-${group.id}`}
                          variant="ghost"
                          size="sm"
                          shape="round"
                          aria-label={
                            group.isLocked
                              ? t("action.view_aria_label", { name: group.fundName })
                              : t("action.edit_aria_label", { name: group.fundName })
                          }
                          icon={group.isLocked ? <Eye size={16} /> : <SquarePen size={16} />}
                          onClick={(e) => {
                            e.stopPropagation();
                            if (groupObject) openModal(groupObject, group.isLocked);
                          }}
                        />
                        <IconButton
                          id={`fund-payment-delete-${group.id}`}
                          variant="danger"
                          size="sm"
                          shape="round"
                          aria-label={t("action.delete_aria_label", { name: group.fundName })}
                          disabled={group.isLocked}
                          icon={<Trash size={16} />}
                          onClick={(e) => {
                            e.stopPropagation();
                            if (!group.isLocked)
                              setDeleteData({ id: group.id, fundName: group.fundName });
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
      </div>

      <EditFundPaymentModal
        isOpen={!!editingPayment}
        payment={editingPayment}
        isReadOnly={isEditingReadOnly}
        onClose={closeModal}
      />

      {/* Delete Confirmation Dialog */}
      <ConfirmationDialog
        id="delete-fund-payment-confirmation"
        isOpen={!!deleteData}
        onCancel={() => setDeleteData(null)}
        closeOnConfirm={false}
        onConfirm={async () => {
          if (deleteData && !deleting.current) {
            // Toasts live in the hook; keep the dialog open on failure for a retry.
            deleting.current = true;
            try {
              const deleted = await deleteGroup(deleteData.id, deleteData.fundName);
              if (deleted) setDeleteData(null);
            } finally {
              deleting.current = false;
            }
          }
        }}
        title={t("list.delete.title")}
        message={t("list.delete.message", { fundName: deleteData?.fundName })}
        confirmLabel={t("list.delete.confirm")}
        cancelLabel={tc("action.cancel")}
        variant="danger"
      />
    </div>
  );
}
