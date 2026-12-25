import { useCallback, useState } from "react";
import type { AmountsToMap, ParseExcelResponse } from "@/bindings";
import { readExcelAmountsToMap } from "../api/gateway";

/** The sheets the user chose and the amounts of theirs to map, each with its proposed type
 * (EXI-110, EXI-252, EXI-270). */
export function useAmountsToMap() {
  const [selectedSheets, setSelectedSheets] = useState<string[]>([]);
  const [answer, setAnswer] = useState<AmountsToMap>({ amounts: [], saved_mappings_read: false });

  const readAmounts = useCallback(async (parsed: ParseExcelResponse, sheets: string[]) => {
    // Kept before the answer: a failed read is retried on the same sheets.
    setSelectedSheets(sheets);
    const result = await readExcelAmountsToMap(parsed, sheets);
    if (result.success) setAnswer(result.data);
    return result;
  }, []);

  return {
    selectedSheets,
    amountsToMap: answer.amounts,
    savedMappingsRead: answer.saved_mappings_read,
    readAmounts,
  };
}
