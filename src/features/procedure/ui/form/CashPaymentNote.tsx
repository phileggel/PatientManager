import type { ComponentProps } from "react";
import { useTranslation } from "react-i18next";
import { useFormatters } from "@/ui/format/formatters";
import { cashPaymentNote } from "../../shared/presenter";

type CashPaymentNoteProps = Parameters<typeof cashPaymentNote>[0] & Pick<ComponentProps<"p">, "id">;

/** What the save does to the procedure's own cash payment (PRC-040 to PRC-043). */
export function CashPaymentNote({ id, ...form }: CashPaymentNoteProps) {
  const { t } = useTranslation("procedure");
  const { formatDate } = useFormatters();
  const note = cashPaymentNote(form);
  if (!note) return null;

  return (
    <p id={id} role="status" className="text-sm text-m3-on-surface-variant">
      {t(note.key, { date: note.paidOn && formatDate(note.paidOn) })}
    </p>
  );
}
