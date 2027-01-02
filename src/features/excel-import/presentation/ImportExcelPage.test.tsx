import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { soundService } from "@/ui/sound/soundService";
import * as excelImportService from "../api/gateway";
import { ImportExcelPage } from "./ImportExcelPage";

vi.mock("../api/gateway");

interface MockAppState {
  procedureTypes: Array<{ id: string; name: string; default_amount: number; category: string }>;
}

vi.mock("@/infra/cache/store", () => ({
  useCacheStore: (selector: (state: MockAppState) => MockAppState["procedureTypes"]) =>
    selector({
      procedureTypes: [
        { id: "type-1", name: "Consultation", default_amount: 100.5, category: "medical" },
        { id: "type-2", name: "Treatment", default_amount: 75.0, category: "medical" },
      ],
    }),
}));

const mockParseExcelFile = vi.fn();
const mockExecuteExcelImport = vi.fn();
const mockReadAmountsToMap = vi.fn();
const mockReadSheetsToImport = vi.fn();

const parsedDataWithProcedures = {
  patients: [
    {
      temp_id: "temp_pat_1",
      name: "Marie Dupont",
      ssn: "1234567890123",
      latest_fund: null,
    },
  ],
  funds: [
    {
      temp_id: "temp_fund_1",
      fund_identifier: "cpam_001",
      fund_name: "CPAM",
      fund_address: null,
    },
  ],
  procedures: [
    {
      patient_temp_id: "temp_pat_1",
      fund_temp_id: "temp_fund_1",
      procedure_type_tmp_id: "temp_proc_type_1",
      amount: 100.5,
      procedure_date: "2025-02-25",
      sheet_month: "Fév",
      payment_method: null,
      confirmed_payment_date: null,
      paid_amount: null,
      awaited_amount: null,
    },
  ],
  sheets: ["Fév"],
  total_records: 3,
  parsing_issues: {
    skipped_rows: [],
    missing_sheets: [],
    unread_sheets: [],
  },
};

const parsedDataNoProcedures = {
  ...parsedDataWithProcedures,
  procedures: [],
  sheets: [],
};

const importExecutionResult = {
  outcome: "Complete",
  left_out: { months: 0, lines: 0, columns: 0 },
  patients_created: 1,
  patients_reused: 0,
  funds_created: 1,
  funds_reused: 0,
  procedures_created: 1,
  procedures_skipped: 0,
  procedures_deleted: 0,
  months_imported: 1,
  refused_sheets: [],
  blocked_months: [],
  missing_sheets: [],
  unread_sheets: [],
  skipped_rows: [],
};

/** What the months of these sheets lose; the others lose nothing. */
function monthsLose(deletions: Record<string, number>) {
  mockReadSheetsToImport.mockImplementation(async (_parsed, _mapping, sheets: string[]) => {
    const months = sheets.map((sheet) => ({
      sheet,
      refused: null,
      procedures_to_delete: deletions[sheet] ?? 0,
    }));
    const total = months.reduce((sum, month) => sum + month.procedures_to_delete, 0);
    return { success: true, data: { sheets: months, procedures_to_delete: total } };
  });
}

const defaultProps = { filePath: "/tmp/data.xlsx", onClose: vi.fn() };

beforeEach(() => {
  vi.clearAllMocks();

  mockParseExcelFile.mockResolvedValue({
    success: true,
    data: parsedDataWithProcedures,
  });

  mockExecuteExcelImport.mockResolvedValue({
    success: true,
    data: importExecutionResult,
  });

  const serviceModule = excelImportService as Record<string, unknown>;
  serviceModule.parseExcelFile = mockParseExcelFile;
  serviceModule.executeExcelImport = mockExecuteExcelImport;
  serviceModule.readExcelSheetsToImport = mockReadSheetsToImport;
  monthsLose({});
  mockReadAmountsToMap.mockResolvedValue({
    success: true,
    data: {
      amounts: [
        {
          procedure_type_tmp_id: "temp_proc_type_1",
          amount: 100.5,
          proposed_type_id: "type-1",
        },
      ],
      saved_mappings_read: true,
    },
  });
  serviceModule.readExcelAmountsToMap = mockReadAmountsToMap;
  serviceModule.saveExcelAmountMappings = vi
    .fn()
    .mockResolvedValue({ success: true, data: undefined });
});

describe("ImportExcelPage", () => {
  it("starts parsing immediately when filePath is provided", async () => {
    render(<ImportExcelPage {...defaultProps} />);
    await waitFor(() => expect(mockParseExcelFile).toHaveBeenCalledWith("/tmp/data.xlsx"));
  });

  it("does not show import result on initial render", () => {
    render(<ImportExcelPage {...defaultProps} />);
    expect(screen.queryByText("Import completed successfully!")).not.toBeInTheDocument();
  });

  it("parses using the filePath prop", async () => {
    render(<ImportExcelPage filePath="/tmp/custom.xlsx" onClose={vi.fn()} />);
    await waitFor(() => expect(mockParseExcelFile).toHaveBeenCalledWith("/tmp/custom.xlsx"));
  });

  it("handles parse error gracefully — shows alert", async () => {
    mockParseExcelFile.mockResolvedValue({
      success: false,
      error: { code: "InvalidFormat" },
    });

    render(<ImportExcelPage {...defaultProps} />);
    await waitFor(() => expect(screen.getByRole("alert")).toBeInTheDocument());
    expect(soundService.play).toHaveBeenCalledWith("refused");
  });

  it("EXI-S8 — says which sheet is too large and where it ends", async () => {
    mockParseExcelFile.mockResolvedValue({
      success: false,
      error: { code: "SheetTooLarge", sheet: "Janvier", last_cell: "XFD1048576" },
    });

    render(<ImportExcelPage {...defaultProps} />);

    expect(await screen.findByRole("alert")).toHaveTextContent(
      'The "Janvier" sheet is too large: it goes as far as cell XFD1048576. Clear what is far from the table, then try again.',
    );
    expect(mockExecuteExcelImport).not.toHaveBeenCalled();
  });

  it("EXI-S9 — says which sheet cannot be read, and imports nothing", async () => {
    mockParseExcelFile.mockResolvedValue({
      success: false,
      error: { code: "SheetUnreadable", sheet: "Patiente" },
    });

    render(<ImportExcelPage {...defaultProps} />);

    expect(await screen.findByRole("alert")).toHaveTextContent(
      'The "Patiente" sheet cannot be read. Open the workbook in Excel, save it again, then try again.',
    );
    expect(mockExecuteExcelImport).not.toHaveBeenCalled();
  });

  it("reads the file again when the user retries after a parse error", async () => {
    const user = userEvent.setup();
    mockParseExcelFile.mockResolvedValueOnce({ success: false, error: { code: "IoError" } });
    render(<ImportExcelPage {...defaultProps} />);
    await screen.findByRole("alert");

    await user.click(document.querySelector("#excel-import-error-retry") as HTMLElement);

    await waitFor(() => expect(mockParseExcelFile).toHaveBeenCalledTimes(2));
    await waitFor(() => expect(screen.queryByRole("alert")).not.toBeInTheDocument());
  });

  it("closes the parse error without reading the file again", async () => {
    const user = userEvent.setup();
    mockParseExcelFile.mockResolvedValueOnce({ success: false, error: { code: "IoError" } });
    render(<ImportExcelPage {...defaultProps} />);
    await screen.findByRole("alert");

    await user.click(document.querySelector("#excel-import-error-dismiss") as HTMLElement);

    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(mockParseExcelFile).toHaveBeenCalledTimes(1);
  });

  it("skips to complete when parsed data has no procedures", async () => {
    mockParseExcelFile.mockResolvedValue({ success: true, data: parsedDataNoProcedures });

    render(<ImportExcelPage {...defaultProps} />);
    await waitFor(() => expect(mockExecuteExcelImport).toHaveBeenCalledOnce());
    expect(mockExecuteExcelImport).toHaveBeenCalledWith(parsedDataNoProcedures, {}, [], {});
    expect(soundService.play).toHaveBeenCalledWith("saved");
  });

  it("says no month was imported for a file whose sheets were skipped whole (EXI-211)", async () => {
    mockParseExcelFile.mockResolvedValue({ success: true, data: parsedDataNoProcedures });
    mockExecuteExcelImport.mockResolvedValue({
      success: true,
      data: {
        ...importExecutionResult,
        outcome: "NoMonthImported",
        left_out: { months: 1, lines: 1, columns: 0 },
        months_imported: 0,
        refused_sheets: [{ sheet: "Jan", reason: "NoAcceptedRow" }],
      },
    });

    render(<ImportExcelPage {...defaultProps} />);

    expect(await screen.findByText("No month imported")).toBeInTheDocument();
    expect(screen.getByText("January refused: no row accepted")).toBeInTheDocument();
    expect(soundService.play).toHaveBeenCalledWith("refused");
  });

  it("shows the import's blocked months in its report (EXI-220)", async () => {
    mockParseExcelFile.mockResolvedValue({ success: true, data: parsedDataNoProcedures });
    mockExecuteExcelImport.mockResolvedValue({
      success: true,
      data: {
        ...importExecutionResult,
        blocked_months: [{ sheet: "Fév", month: "2026-02", procedures: [] }],
      },
    });

    render(<ImportExcelPage {...defaultProps} />);
    await userEvent.click(await screen.findByRole("button", { name: "View import report" }));

    expect(screen.getByText("February 2026 blocked by 0 procedures")).toBeInTheDocument();
  });

  it("does not call executeExcelImport before mapping is confirmed", async () => {
    render(<ImportExcelPage {...defaultProps} />);
    await waitFor(() => expect(mockParseExcelFile).toHaveBeenCalled());
    expect(mockExecuteExcelImport).not.toHaveBeenCalled();
  });

  it("does not show error alert initially", () => {
    render(<ImportExcelPage {...defaultProps} />);
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("does not show import result counts on initial render", () => {
    render(<ImportExcelPage {...defaultProps} />);
    expect(screen.queryByText("Patients processed")).not.toBeInTheDocument();
    expect(screen.queryByText("Procedures created")).not.toBeInTheDocument();
  });

  // -------------------------------------------------------------------------
  // handleSheetSelectionConfirm — EXI-110 / EXI-270 (plan §9, [unit-test-needed])
  //
  // After parse completes the page must transition to "sheet_selection" step
  // (not the old "month_selection"), and the confirm handler must advance
  // to "mapping_procedure_types".  The state field is selectedSheets (renamed).
  // -------------------------------------------------------------------------

  it("transitions to sheet_selection step after successful parse with procedures", async () => {
    // The page's Step union must use "sheet_selection" — if it still says
    // "month_selection" the ProgressIndicator will not find the new key and
    // the SheetSelectionStep will not render.  This test fails until §9 renames
    // the Step union and the setCurrentStep call.
    render(<ImportExcelPage {...defaultProps} />);
    await waitFor(() =>
      // SheetSelectionStep (new component) must be rendered — its continue button is
      // the discriminator.  The button label comes from sheetSelection.continue i18n key.
      expect(screen.queryByRole("button", { name: /continue/i })).toBeInTheDocument(),
    );
  });

  it("handleSheetSelectionConfirm advances to mapping_procedure_types after sheet selection", async () => {
    // Render and wait for sheet selection step
    render(<ImportExcelPage {...defaultProps} />);
    await waitFor(() =>
      expect(screen.queryByRole("button", { name: /continue/i })).toBeInTheDocument(),
    );
    // Confirm sheet selection — triggers handleSheetSelectionConfirm
    await userEvent.click(screen.getByRole("button", { name: /continue/i }));
    // The mapping modal title should appear (mapping.modalTitle i18n key: "Map Procedure Types")
    await waitFor(() => expect(screen.queryByText("Map Procedure Types")).toBeInTheDocument());
    // executeExcelImport must NOT have been called yet
    expect(mockExecuteExcelImport).not.toHaveBeenCalled();
  });

  it("asks to map the amounts of the selected sheets", async () => {
    render(<ImportExcelPage {...defaultProps} />);
    await userEvent.click(await screen.findByRole("button", { name: /continue/i }));

    expect(await screen.findByText("Map Procedure Types")).toBeInTheDocument();
    expect(mockReadAmountsToMap).toHaveBeenCalledWith(parsedDataWithProcedures, ["Fév"]);
    expect(
      document.getElementById("excel-import-mapping-type-temp_proc_type_1"),
    ).toBeInTheDocument();
  });

  it("EXI-231: imports and saves no mapping when the saved ones could not be read", async () => {
    mockReadAmountsToMap.mockResolvedValue({
      success: true,
      data: {
        amounts: [
          { procedure_type_tmp_id: "temp_proc_type_1", amount: 100.5, proposed_type_id: "type-1" },
        ],
        saved_mappings_read: false,
      },
    });
    render(<ImportExcelPage {...defaultProps} />);
    await userEvent.click(await screen.findByRole("button", { name: /continue/i }));
    await screen.findByText("Map Procedure Types");

    await userEvent.click(
      document.getElementById("excel-import-mapping-continue") as HTMLButtonElement,
    );

    await waitFor(() => expect(mockExecuteExcelImport).toHaveBeenCalledOnce());
    expect(excelImportService.saveExcelAmountMappings).not.toHaveBeenCalled();
  });

  it("stays on the sheets and says so when their amounts cannot be read", async () => {
    mockReadAmountsToMap.mockResolvedValue({ success: false, error: { code: "ImportFailed" } });
    render(<ImportExcelPage {...defaultProps} />);
    await userEvent.click(await screen.findByRole("button", { name: /continue/i }));

    expect(await screen.findByRole("alert")).toBeInTheDocument();
    expect(document.getElementById("sheet-selection-sheet-Fév")).toBeInTheDocument();
    expect(screen.queryByText("Map Procedure Types")).not.toBeInTheDocument();
    expect(soundService.play).toHaveBeenCalledWith("refused");
  });

  it("retries the reading of the amounts on the same sheets, without a new parse", async () => {
    mockParseExcelFile.mockResolvedValue({
      success: true,
      data: { ...parsedDataWithProcedures, sheets: ["Fév", "Mars"] },
    });
    mockReadAmountsToMap.mockResolvedValueOnce({
      success: false,
      error: { code: "ImportFailed" },
    });
    render(<ImportExcelPage {...defaultProps} />);
    await waitFor(() =>
      expect(document.getElementById("sheet-selection-sheet-Mars")).toBeInTheDocument(),
    );
    await userEvent.click(document.getElementById("sheet-selection-sheet-Mars") as HTMLElement);
    await userEvent.click(screen.getByRole("button", { name: /continue/i }));

    await userEvent.click(await screen.findByRole("button", { name: /retry/i }));

    expect(await screen.findByText("Map Procedure Types")).toBeInTheDocument();
    expect(mockReadAmountsToMap.mock.calls.map((call) => call[1])).toEqual([["Fév"], ["Fév"]]);
    expect(mockParseExcelFile).toHaveBeenCalledOnce();
  });

  // -------------------------------------------------------------------------
  // handleMappingComplete — EXI-270 (plan §9, [unit-test-needed])
  //
  // executeExcelImport must be called with selectedSheets (canonical names)
  // as the third positional argument — not selectedMonths.
  // -------------------------------------------------------------------------

  it("handleMappingComplete calls executeExcelImport with selectedSheets as the third arg", async () => {
    render(<ImportExcelPage {...defaultProps} />);

    // Wait for sheet-selection step
    await waitFor(() =>
      expect(screen.queryByRole("button", { name: /continue/i })).toBeInTheDocument(),
    );
    // Confirm sheets
    await userEvent.click(screen.getByRole("button", { name: /continue/i }));
    // Wait for mapping modal
    await waitFor(() => expect(screen.queryByText("Map Procedure Types")).toBeInTheDocument());
    // Complete mapping — ProcedureTypeMappingStep's "Continue" submit button
    // (i18n key mapping.continue).  In tests the modal renders with a Continue button.
    await userEvent.click(screen.getByRole("button", { name: /^continue$/i }));

    await waitFor(() => expect(mockExecuteExcelImport).toHaveBeenCalledOnce());

    // Third positional arg must be an array of sheet names, not months
    const callArgs = mockExecuteExcelImport.mock.calls[0] as [unknown, unknown, string[]];
    const sheetsArg = callArgs[2];
    expect(Array.isArray(sheetsArg)).toBe(true);
  });
});

describe("ImportExcelPage — a failed import (#621)", () => {
  async function confirmMapping() {
    await waitFor(() =>
      expect(screen.queryByRole("button", { name: /continue/i })).toBeInTheDocument(),
    );
    await userEvent.click(screen.getByRole("button", { name: /continue/i }));
    await waitFor(() => expect(screen.queryByText("Map Procedure Types")).toBeInTheDocument());
    await userEvent.click(screen.getByRole("button", { name: /^continue$/i }));
  }

  it("shows the failure in the mapping modal, and confirming again imports the same parse", async () => {
    mockExecuteExcelImport
      .mockResolvedValueOnce({ success: false, error: { code: "ImportFailed" } })
      .mockResolvedValueOnce({ success: true, data: importExecutionResult });

    render(<ImportExcelPage {...defaultProps} />);
    await confirmMapping();

    await waitFor(() =>
      expect(document.getElementById("excel-import-mapping-failure")).not.toBeNull(),
    );
    expect(
      document
        .getElementById("excel-mapping-procedure-types-modal")
        ?.contains(document.getElementById("excel-import-mapping-failure")),
    ).toBe(true);

    await userEvent.click(screen.getByRole("button", { name: /^continue$/i }));

    await waitFor(() => expect(mockExecuteExcelImport).toHaveBeenCalledTimes(2));
    expect(mockParseExcelFile).toHaveBeenCalledOnce();
    expect(mockExecuteExcelImport.mock.calls[1]?.[0]).toBe(
      mockExecuteExcelImport.mock.calls[0]?.[0],
    );
  });

  it("keeps the user's own choices after a failure", async () => {
    mockExecuteExcelImport.mockResolvedValueOnce({
      success: false,
      error: { code: "ImportFailed" },
    });

    render(<ImportExcelPage {...defaultProps} />);
    await waitFor(() =>
      expect(screen.queryByRole("button", { name: /continue/i })).toBeInTheDocument(),
    );
    await userEvent.click(screen.getByRole("button", { name: /continue/i }));
    await waitFor(() => expect(screen.queryByText("Map Procedure Types")).toBeInTheDocument());
    const select = (await screen.findAllByRole("combobox"))[0] as HTMLSelectElement;
    await userEvent.selectOptions(select, "type-2");
    await userEvent.click(screen.getByRole("button", { name: /^continue$/i }));

    await waitFor(() =>
      expect(document.getElementById("excel-import-mapping-failure")).not.toBeNull(),
    );
    expect(((await screen.findAllByRole("combobox"))[0] as HTMLSelectElement).value).toBe("type-2");
    expect(soundService.play).toHaveBeenCalledWith("refused");
  });

  it("names a type deleted since the mapping (EXI-151)", async () => {
    mockExecuteExcelImport.mockResolvedValueOnce({
      success: false,
      error: { code: "ProcedureTypeNotFound", procedure_type_id: "type-1" },
    });

    render(<ImportExcelPage {...defaultProps} />);
    await confirmMapping();

    await waitFor(() =>
      expect(document.getElementById("excel-import-mapping-failure")?.textContent).toContain(
        "Consultation",
      ),
    );
  });
});

describe("ImportExcelPage — a call that throws shows a translated message (ticket #1062)", () => {
  const UNKNOWN = "An unexpected error occurred.";
  const toContinue = async () =>
    userEvent.click(await screen.findByRole("button", { name: /^continue$/i }));

  it("on reading the file", async () => {
    mockParseExcelFile.mockRejectedValue(new Error("ipc down"));
    render(<ImportExcelPage {...defaultProps} />);

    expect(await screen.findByText(UNKNOWN)).toBeInTheDocument();
    expect(screen.queryByText(/ipc down/)).not.toBeInTheDocument();
  });

  it("on reading the amounts", async () => {
    mockReadAmountsToMap.mockRejectedValue(new Error("ipc down"));
    render(<ImportExcelPage {...defaultProps} />);
    await toContinue();

    expect(await screen.findByText(UNKNOWN)).toBeInTheDocument();
    expect(screen.queryByText(/ipc down/)).not.toBeInTheDocument();
  });

  it("on importing", async () => {
    mockExecuteExcelImport.mockRejectedValue(new Error("ipc down"));
    render(<ImportExcelPage {...defaultProps} />);
    await toContinue();
    await screen.findByText("Map Procedure Types");
    await toContinue();

    expect(await screen.findByText(UNKNOWN)).toBeInTheDocument();
    expect(screen.queryByText(/ipc down/)).not.toBeInTheDocument();
  });
});

describe("ImportExcelPage — what the import deletes (EXI-168 to EXI-174)", () => {
  const MAPPING = { temp_proc_type_1: "type-1" };
  const toContinue = async () =>
    userEvent.click(await screen.findByRole("button", { name: /^continue$/i }));
  const question = () => document.getElementById("excel-import-deletion-confirmation");

  async function mapped() {
    render(<ImportExcelPage {...defaultProps} />);
    await toContinue();
    await screen.findByText("Map Procedure Types");
    await toContinue();
  }

  it("exi_s33 nothing is imported when the user cancels, and the mapping stays", async () => {
    monthsLose({ Fév: 14 });
    await mapped();

    await waitFor(() => expect(question()).not.toBeNull());
    expect(question()).toHaveTextContent("Delete 14 recorded procedures?");
    expect(question()).toHaveTextContent("those typed by hand included");
    expect(question()).toHaveTextContent("February14 procedures");
    await userEvent.click(screen.getByRole("button", { name: "Cancel" }));

    expect(question()).toBeNull();
    expect(mockExecuteExcelImport).not.toHaveBeenCalled();
    expect(screen.getByText("Map Procedure Types")).toBeInTheDocument();
  });

  it("exi_s34 the import is given what the user confirmed", async () => {
    monthsLose({ Fév: 14 });
    await mapped();

    await userEvent.click(await screen.findByRole("button", { name: "Delete and import" }));

    await waitFor(() => expect(mockExecuteExcelImport).toHaveBeenCalledOnce());
    expect(mockReadSheetsToImport).toHaveBeenLastCalledWith(parsedDataWithProcedures, MAPPING, [
      "Fév",
    ]);
    expect(mockExecuteExcelImport).toHaveBeenCalledWith(
      parsedDataWithProcedures,
      MAPPING,
      ["Fév"],
      {
        Fév: 14,
      },
    );
  });

  it("exi_s35 nothing is asked of months that hold nothing", async () => {
    await mapped();

    await waitFor(() => expect(mockExecuteExcelImport).toHaveBeenCalledOnce());
    expect(mockExecuteExcelImport.mock.calls[0]?.[3]).toEqual({});
    expect(question()).toBeNull();
  });

  it("snd_s3 one month refused: the refusal's sound alone", async () => {
    mockExecuteExcelImport.mockResolvedValue({
      success: true,
      data: {
        ...importExecutionResult,
        outcome: "Partial",
        left_out: { months: 1, lines: 1, columns: 0 },
        months_imported: 1,
        refused_sheets: [{ sheet: "Jan", reason: "NoAcceptedRow" }],
      },
    });
    await mapped();

    expect(await screen.findByText(/partially/i)).toBeInTheDocument();
    expect(vi.mocked(soundService.play).mock.calls).toEqual([["refused"]]);
  });

  it("snd_s6 one line left out: the refusal's sound alone, and the report opens from the notice", async () => {
    mockExecuteExcelImport.mockResolvedValue({
      success: true,
      data: {
        ...importExecutionResult,
        outcome: "Partial",
        left_out: { months: 0, lines: 1, columns: 0 },
      },
    });
    await mapped();

    expect(await screen.findByText("1 row was not imported.")).toBeInTheDocument();
    expect(vi.mocked(soundService.play).mock.calls).toEqual([["refused"]]);

    await userEvent.click(screen.getByRole("button", { name: "View import report" }));
    expect(screen.getByRole("dialog")).toBeInTheDocument();
  });

  it("exi_174 more to delete than confirmed: the numbers are read and asked again", async () => {
    monthsLose({ Fév: 14 });
    await mapped();
    monthsLose({ Fév: 15 });
    mockExecuteExcelImport.mockResolvedValueOnce({
      success: false,
      error: { code: "DeletionNotConfirmed" },
    });

    await userEvent.click(await screen.findByRole("button", { name: "Delete and import" }));

    await waitFor(() => expect(question()).toHaveTextContent("Delete 15 recorded procedures?"));
    expect(question()).toHaveTextContent(
      "Nothing was imported: the number of procedures to delete has changed.",
    );
    await userEvent.click(screen.getByRole("button", { name: "Delete and import" }));
    await waitFor(() => expect(mockExecuteExcelImport).toHaveBeenCalledTimes(2));
    expect(mockExecuteExcelImport.mock.calls[1]?.[3]).toEqual({ Fév: 15 });
  });

  it("exi_169 the import does not start when the numbers cannot be read", async () => {
    mockReadSheetsToImport.mockResolvedValue({ success: false, error: { code: "ImportFailed" } });
    render(<ImportExcelPage {...defaultProps} />);

    expect(await screen.findByRole("alert")).toBeInTheDocument();
    expect(document.getElementById("sheet-selection-continue")).toBeNull();
  });

  it("exi_169 nor after the mapping: the mapping stays and says so", async () => {
    render(<ImportExcelPage {...defaultProps} />);
    await toContinue();
    await screen.findByText("Map Procedure Types");
    mockReadSheetsToImport.mockResolvedValue({ success: false, error: { code: "ImportFailed" } });
    await toContinue();

    await waitFor(() =>
      expect(document.getElementById("excel-import-mapping-failure")).not.toBeNull(),
    );
    expect(mockExecuteExcelImport).not.toHaveBeenCalled();
    expect(soundService.play).toHaveBeenCalledWith("refused");
  });
});
