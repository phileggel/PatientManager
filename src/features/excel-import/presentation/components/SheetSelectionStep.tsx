import { useState } from "react";
import { useTranslation } from "react-i18next";
import type { SheetToImport } from "@/bindings";
import { Button } from "@/ui/components/button";
import { SheetNote } from "./SheetNote";

interface SheetSelectionStepProps {
  /** The sheets of the workbook, in month order. */
  sheets: SheetToImport[];
  onConfirm: (selectedSheets: string[]) => void;
  isLoading: boolean;
}

export function SheetSelectionStep({ sheets, onConfirm, isLoading }: SheetSelectionStepProps) {
  const { t } = useTranslation("excel-import");
  const [selected, setSelected] = useState<Set<string>>(new Set(sheets.map(({ sheet }) => sheet)));

  const toggleSheet = (sheet: string) => {
    setSelected((prev) => {
      const next = new Set(prev);
      if (next.has(sheet)) {
        next.delete(sheet);
      } else {
        next.add(sheet);
      }
      return next;
    });
  };

  const toggleAll = () => {
    if (selected.size === sheets.length) {
      setSelected(new Set());
    } else {
      setSelected(new Set(sheets.map(({ sheet }) => sheet)));
    }
  };

  const allSelected = selected.size === sheets.length;

  return (
    <div className="space-y-4">
      <div>
        <h2 className="text-lg font-semibold text-m3-on-surface">{t("sheet_selection.title")}</h2>
        <p className="text-sm text-m3-on-surface-variant mt-1">
          {t("sheet_selection.description")}
        </p>
      </div>

      <div className="rounded-xl overflow-hidden bg-m3-surface-container-low">
        {/* Select all header */}
        <div className="flex items-center gap-3 px-4 py-3 bg-m3-surface-container">
          <input
            id="sheet-selection-select-all"
            type="checkbox"
            checked={allSelected}
            onChange={toggleAll}
            className="w-4 h-4 accent-primary-60"
          />
          <label
            htmlFor="sheet-selection-select-all"
            className="text-sm font-medium text-m3-on-surface-variant cursor-pointer"
          >
            {allSelected ? t("sheet_selection.deselect_all") : t("sheet_selection.select_all")}
          </label>
          <span className="ml-auto text-xs text-m3-on-surface-variant">
            {selected.size}/{sheets.length} {t("sheet_selection.sheets_selected")}
          </span>
        </div>

        {/* Sheet list */}
        <ul className="flex flex-col">
          {sheets.map(({ sheet, ...month }) => (
            <li key={sheet} className="flex items-center gap-3 px-4 py-3">
              <input
                id={`sheet-selection-sheet-${sheet}`}
                type="checkbox"
                checked={selected.has(sheet)}
                onChange={() => toggleSheet(sheet)}
                aria-describedby={
                  month.refused !== null || month.procedures_to_delete > 0
                    ? `sheet-note-${sheet}`
                    : undefined
                }
                className="w-4 h-4 accent-primary-60"
              />
              <label
                htmlFor={`sheet-selection-sheet-${sheet}`}
                className="text-sm text-m3-on-surface cursor-pointer flex-1"
              >
                {t(`sheet_selection.sheets.${sheet}`)}
              </label>
              <SheetNote sheet={{ sheet, ...month }} />
            </li>
          ))}
        </ul>
      </div>

      <div className="flex justify-end">
        <Button
          id="sheet-selection-continue"
          onClick={() => onConfirm(Array.from(selected))}
          disabled={isLoading || selected.size === 0}
        >
          {t("sheet_selection.continue")}
        </Button>
      </div>
    </div>
  );
}
