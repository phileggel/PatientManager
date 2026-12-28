import { useTranslation } from "react-i18next";
import type { SheetToImport } from "@/bindings";
import { Tag } from "@/ui/components";
import { sheetRefusalKey } from "../../shared/unreadSheetPresenter";

interface SheetNoteProps {
  sheet: SheetToImport;
}

/** What the import would do to the month of a sheet, when it is not only an addition (EXI-168,
 * EXI-173). */
export function SheetNote({ sheet: { sheet, refused, procedures_to_delete } }: SheetNoteProps) {
  const { t } = useTranslation("excel-import");
  const id = `sheet-note-${sheet}`;

  if (refused !== null) {
    return (
      <Tag id={id} tone="aside">
        {t(sheetRefusalKey(refused))}
      </Tag>
    );
  }
  if (procedures_to_delete === 0) return null;
  return (
    <Tag id={id} tone="action">
      {t("sheet_selection.will_delete", { count: procedures_to_delete })}
    </Tag>
  );
}
