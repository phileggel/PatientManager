import { beforeEach, describe, expect, it, vi } from "vitest";

const mockSave = vi.hoisted(() => vi.fn());
const mockReport = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/plugin-dialog", () => ({ save: mockSave }));
vi.mock("@/bindings", () => ({ commands: { generateDiagnosticReport: mockReport } }));
vi.mock("@/infra/logger", () => ({
  logger: { info: vi.fn(), error: vi.fn(), debug: vi.fn(), warn: vi.fn() },
}));

import { generateDiagnosticReport, pickDiagnosticReportPath } from "./gateway";

describe("diagnostic-report/gateway", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    delete (window as Window).__e2e;
  });

  it("test_dgr_011_calls_save_with_the_txt_filter_and_the_default_name", async () => {
    mockSave.mockResolvedValue("/home/u/diagnostic.txt");
    const result = await pickDiagnosticReportPath(
      "Save the report",
      "diagnostic-20260101.txt",
      "Reports",
    );
    expect(mockSave).toHaveBeenCalledWith({
      title: "Save the report",
      defaultPath: "diagnostic-20260101.txt",
      filters: [{ name: "Reports", extensions: ["txt"] }],
    });
    expect(result).toBe("/home/u/diagnostic.txt");
  });

  // E12: e2e override
  it("returns the override and skips save() when window.__e2e.pickDiagnosticReportPath is set", async () => {
    window.__e2e = { pickDiagnosticReportPath: "/fixture/diagnostic.txt" };
    expect(await pickDiagnosticReportPath("t", "d.txt", "f")).toBe("/fixture/diagnostic.txt");
    expect(mockSave).not.toHaveBeenCalled();
  });

  it("test_dgr_020_passes_the_destination_and_gives_back_the_support_code", async () => {
    mockReport.mockResolvedValue({ status: "ok", data: { support_code: "K7QF-2M4X" } });
    expect(await generateDiagnosticReport("/home/u/diagnostic.txt")).toEqual({
      success: true,
      data: { support_code: "K7QF-2M4X" },
    });
    expect(mockReport).toHaveBeenCalledWith("/home/u/diagnostic.txt");
  });

  it("test_dgr_015_passes_a_typed_error_through", async () => {
    mockReport.mockResolvedValue({ status: "error", error: { code: "PathRejected" } });
    expect(await generateDiagnosticReport("/elsewhere/diagnostic.txt")).toEqual({
      success: false,
      error: { code: "PathRejected" },
    });
  });
});
