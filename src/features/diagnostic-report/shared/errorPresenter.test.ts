import { describe, expect, it } from "vitest";
import type { DiagnosticReportError } from "@/bindings";
import { formatDiagnosticReportError } from "./errorPresenter";

describe("formatDiagnosticReportError", () => {
  it("test_dgr_015_maps_every_code_to_its_i18n_key", () => {
    const cases: Array<[DiagnosticReportError["code"], string]> = [
      ["HomeUnresolved", "diagnostic-report:errors.home_unresolved"],
      ["PathRejected", "diagnostic-report:errors.path_rejected"],
      ["ReportFailed", "diagnostic-report:errors.report_failed"],
      ["NoStartupFailure", "diagnostic-report:errors.report_failed"],
    ];
    for (const [code, key] of cases) {
      expect(formatDiagnosticReportError({ code }).key).toBe(key);
    }
  });
});
