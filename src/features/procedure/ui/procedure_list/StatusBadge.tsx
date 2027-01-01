import { useTranslation } from "react-i18next";
import { Tag } from "@/ui/components";
import { StatusLabel } from "./StatusLabel";

interface StatusBadgeProps {
  status: string | null | undefined;
  /** PRO-340 */
  isWrittenOff?: boolean;
}

function getBadgeColor(status: string | null | undefined): string {
  switch (status?.toUpperCase()) {
    case "CREATED":
      return "bg-m3-secondary-container text-m3-on-secondary-container";
    case "RECONCILED":
      return "bg-m3-tertiary-container text-m3-on-tertiary-container";
    // PRO-090: a partial status is the outline of its family's badge.
    case "PARTIALLY_RECONCILED":
      return "border border-m3-tertiary text-m3-tertiary";
    case "PARTIALLY_FUND_PAID":
      return "border border-m3-primary text-m3-primary";
    case "DIRECTLY_PAID":
    case "FUND_PAID":
    case "IMPORT_DIRECTLY_PAID":
    case "IMPORT_FUND_PAID":
      return "bg-m3-primary-container text-m3-on-primary-container";
    case "OVERPAID":
    case "OVERPAYMENT_REFUND":
      return "bg-m3-error-container text-m3-on-error-container";
    default:
      return "bg-m3-surface-container-high text-m3-on-surface-variant";
  }
}

/** What a procedure is: a write-off stands in place of `CREATED`, beside any other status. */
export function StatusBadge({ status, isWrittenOff = false }: StatusBadgeProps) {
  const { t } = useTranslation("procedure");
  const isStatusShown = !(isWrittenOff && status === "CREATED");

  return (
    <>
      {isStatusShown && (
        <span
          className={`inline-flex items-center px-2 py-1 rounded-full text-xs font-medium ${getBadgeColor(status)}`}
        >
          <StatusLabel status={status} />
        </span>
      )}
      {isWrittenOff && <Tag tone="aside">{t("written_off.tag")}</Tag>}
    </>
  );
}
