import { useTranslation } from "react-i18next";

/** What a status is called, alone. */
export function StatusLabel({ status }: { status: string | null | undefined }) {
  const { t } = useTranslation("procedure");
  const upper = status?.toUpperCase() ?? "";
  const isAnyPaid = [
    "DIRECTLY_PAID",
    "FUND_PAID",
    "IMPORT_DIRECTLY_PAID",
    "IMPORT_FUND_PAID",
  ].includes(upper);
  const key = isAnyPaid ? "paid" : (status?.toLowerCase() ?? "none");
  return t(`status.${key}`, { defaultValue: "—" });
}
