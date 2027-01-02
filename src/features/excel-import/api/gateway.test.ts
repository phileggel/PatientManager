import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ImportExecutionResult, ParseExcelResponse, SkippedRow } from "@/bindings";
import { commands } from "@/bindings";
import { logger } from "@/infra/logger";
import * as gateway from "./gateway";

// Gateway tests mock at the bindings boundary — the gateway is a typed pass-through
// over commands.* (F3). We assert that the renamed selectedSheets arg is forwarded
// positionally and that skipped_rows flows back without transformation (EXI-290).

vi.mock("@/bindings", () => ({
  commands: {
    parseExcelFile: vi.fn(),
    readExcelAmountsToMap: vi.fn(),
    executeExcelImport: vi.fn(),
    readExcelSheetsToImport: vi.fn(),
    saveExcelAmountMappings: vi.fn(),
  },
}));

// Minimal ParseExcelResponse fixture
const minimalParsedData: ParseExcelResponse = {
  patients: [],
  patients_listed: true,
  row_ssns: [],
  funds: [],
  procedures: [],
  sheets: [],
  total_records: 0,
  parsing_issues: { skipped_rows: [], missing_sheets: [], unread_sheets: [] },
};

// Minimal ImportExecutionResult with no skipped procedures
const baseExecutionResult: ImportExecutionResult = {
  outcome: "Complete",
  left_out: { months: 0, lines: 0, columns: 0 },
  patients_created: 1,
  patients_reused: 0,
  funds_created: 1,
  funds_reused: 0,
  procedures_created: 3,
  procedures_skipped: 0,
  procedures_deleted: 0,
  months_imported: 1,
  refused_sheets: [],
  blocked_months: [],
  missing_sheets: [],
  unread_sheets: [],
  skipped_rows: [],
};

describe("excel-import gateway — readExcelAmountsToMap", () => {
  it("asks for the amounts of the selected sheets and returns them unchanged", async () => {
    const amounts = {
      amounts: [{ procedure_type_tmp_id: "tmp-1", amount: 50000, proposed_type_id: "type-1" }],
      saved_mappings_read: true,
    };
    vi.mocked(commands.readExcelAmountsToMap).mockResolvedValue({ status: "ok", data: amounts });

    const result = await gateway.readExcelAmountsToMap(minimalParsedData, ["Jan"]);

    expect(commands.readExcelAmountsToMap).toHaveBeenCalledWith(minimalParsedData, ["Jan"]);
    expect(result).toEqual({ success: true, data: amounts });
  });

  it("returns the typed error", async () => {
    const error = { code: "ImportFailed" } as const;
    vi.mocked(commands.readExcelAmountsToMap).mockResolvedValue({ status: "error", error });

    expect(await gateway.readExcelAmountsToMap(minimalParsedData, ["Jan"])).toEqual({
      success: false,
      error,
    });
  });
});

describe("excel-import gateway — saveExcelAmountMappings", () => {
  const mappings = [{ amount: 40000, procedure_type_id: "type-1" }];

  it.each([
    [
      "a refused save",
      () =>
        vi
          .mocked(commands.saveExcelAmountMappings)
          .mockResolvedValue({ status: "error", error: { code: "DatabaseError" } }),
    ],
    [
      "a call that fails",
      () => vi.mocked(commands.saveExcelAmountMappings).mockRejectedValue(new Error("ipc")),
    ],
  ])("EXI-232: %s is only logged, and the import goes on", async (_, fail) => {
    const logged = vi.spyOn(logger, "error").mockImplementation(() => {});
    fail();

    await expect(gateway.saveExcelAmountMappings(mappings)).resolves.toBeUndefined();

    expect(logged).toHaveBeenCalledOnce();
    logged.mockRestore();
  });
});

describe("excel-import gateway — readExcelSheetsToImport", () => {
  it("gives what each month loses, or the typed error", async () => {
    const months = {
      sheets: [{ sheet: "Jan", refused: null, procedures_to_delete: 14 }],
      procedures_to_delete: 14,
    };
    vi.mocked(commands.readExcelSheetsToImport)
      .mockResolvedValueOnce({ status: "ok", data: months })
      .mockResolvedValueOnce({ status: "error", error: { code: "ImportFailed" } });
    const read = () => gateway.readExcelSheetsToImport(minimalParsedData, null, ["Jan"]);

    expect(await read()).toEqual({ success: true, data: months });
    expect(await read()).toEqual({ success: false, error: { code: "ImportFailed" } });
    expect(commands.readExcelSheetsToImport).toHaveBeenCalledWith(minimalParsedData, null, ["Jan"]);
  });
});

describe("excel-import gateway — executeExcelImport", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  // EXI-270 — selectedSheets (renamed from selectedMonths) is passed as the third
  // positional arg to commands.executeExcelImport
  it("forwards selectedSheets as the third positional arg to commands.executeExcelImport", async () => {
    vi.mocked(commands.executeExcelImport).mockResolvedValue({
      status: "ok",
      data: baseExecutionResult,
    });

    const selectedSheets = ["Jan", "Fév", "Mars"];
    const typeMapping = { "tmp-uuid-1": "proc-type-id-1" };

    await gateway.executeExcelImport(minimalParsedData, typeMapping, selectedSheets, { Jan: 14 });

    expect(commands.executeExcelImport).toHaveBeenCalledWith(
      minimalParsedData,
      typeMapping,
      selectedSheets,
      { Jan: 14 },
    );
  });

  // Canonical sheet names — the third arg carries "Jan", "Fév", … not "2026-01" etc.
  it("passes canonical sheet names, not YYYY-MM month strings", async () => {
    vi.mocked(commands.executeExcelImport).mockResolvedValue({
      status: "ok",
      data: baseExecutionResult,
    });

    const canonicalSheets = ["Jan", "Fév"];

    await gateway.executeExcelImport(minimalParsedData, {}, canonicalSheets, {});

    const callArgs = vi.mocked(commands.executeExcelImport).mock.calls[0];
    if (!callArgs) throw new Error("expected at least one call to commands.executeExcelImport");
    const sheetArg = callArgs[2] as string[];
    expect(sheetArg).toEqual(["Jan", "Fév"]);
    expect(sheetArg).not.toContain("2026-01");
    expect(sheetArg).not.toContain("2026-02");
  });

  // ok pass-through — success result returns success:true with data (EXI-270/EXI-290 combined)
  it("returns success:true with ImportExecutionResult on ok response", async () => {
    vi.mocked(commands.executeExcelImport).mockResolvedValue({
      status: "ok",
      data: baseExecutionResult,
    });

    const result = await gateway.executeExcelImport(minimalParsedData, {}, ["Jan"], {});

    expect(result.success).toBe(true);
    expect(result.data).toEqual(baseExecutionResult);
  });

  // EXI-290 — skipped_rows array flows back to the caller without transformation
  it("passes skipped_rows from ImportExecutionResult through without transformation", async () => {
    const executeSkips: SkippedRow[] = [
      {
        sheet: "Jan",
        row_number: 5,
        patient_name: "Claire Exemple",
        reason: { code: "InvalidProcedureDate", value: "32/01/2026" },
      },
      {
        sheet: "Fév",
        row_number: 12,
        patient_name: "Claire Exemple",
        reason: { code: "DateOutsideSheetMonth", date: "2026-01-15" },
      },
    ];
    const resultWithSkips: ImportExecutionResult = {
      ...baseExecutionResult,
      procedures_skipped: 2,
      skipped_rows: executeSkips,
    };

    vi.mocked(commands.executeExcelImport).mockResolvedValue({
      status: "ok",
      data: resultWithSkips,
    });

    const result = await gateway.executeExcelImport(minimalParsedData, {}, ["Jan", "Fév"], {});

    expect(result.success).toBe(true);
    expect(result.data?.skipped_rows).toHaveLength(2);
    expect(result.data?.skipped_rows).toEqual(executeSkips);
  });

  // EXI-290 — empty skipped_rows array flows back unchanged
  it("returns empty skipped_rows array when no execute-time skips occurred", async () => {
    vi.mocked(commands.executeExcelImport).mockResolvedValue({
      status: "ok",
      data: { ...baseExecutionResult, skipped_rows: [] },
    });

    const result = await gateway.executeExcelImport(minimalParsedData, {}, ["Jan"], {});

    expect(result.data?.skipped_rows).toEqual([]);
  });

  // error pass-through — gateway surfaces the typed ExcelImportError verbatim
  // in success:false (F27 — no throw, no transformation)
  it("returns success:false with the typed error on error response", async () => {
    vi.mocked(commands.executeExcelImport).mockResolvedValue({
      status: "error",
      error: { code: "ImportFailed" },
    });

    const result = await gateway.executeExcelImport(minimalParsedData, {}, ["Jan"], {});

    expect(result.success).toBe(false);
    expect(result.error).toEqual({ code: "ImportFailed" });
    expect(result.data).toBeUndefined();
  });

  // empty selectedSheets — valid call, passes empty array through
  it("forwards an empty selectedSheets array correctly", async () => {
    vi.mocked(commands.executeExcelImport).mockResolvedValue({
      status: "ok",
      data: { ...baseExecutionResult, procedures_created: 0 },
    });

    await gateway.executeExcelImport(minimalParsedData, {}, [], {});

    expect(commands.executeExcelImport).toHaveBeenCalledWith(minimalParsedData, {}, [], {});
  });
});
