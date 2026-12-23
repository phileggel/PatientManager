import { useCallback, useState } from "react";
import type { AmountToMap, ParseExcelResponse } from "@/bindings";
import { readExcelAmountsToMap } from "../api/gateway";

/** The sheets the user chose and the amounts of theirs to map (EXI-110, EXI-270). */
export function useAmountsToMap() {
  const [selectedSheets, setSelectedSheets] = useState<string[]>([]);
  const [amountsToMap, setAmountsToMap] = useState<AmountToMap[]>([]);

  const readAmounts = useCallback(async (parsed: ParseExcelResponse, sheets: string[]) => {
    // Kept before the answer: a failed read is retried on the same sheets.
    setSelectedSheets(sheets);
    const result = await readExcelAmountsToMap(parsed, sheets);
    if (result.success) setAmountsToMap(result.data);
    return result;
  }, []);

  return { selectedSheets, amountsToMap, readAmounts };
}
