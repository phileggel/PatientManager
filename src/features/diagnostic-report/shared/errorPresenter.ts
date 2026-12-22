import type { DiagnosticReportError } from "@/bindings";

/** F27 layer 3 for the diagnostic report (DGR-015). Exhaustive over the union. */
export function formatDiagnosticReportError(err: DiagnosticReportError): { key: string } {
  switch (err.code) {
    case "HomeUnresolved":
      return { key: "diagnostic-report:errors.home_unresolved" };
    case "PathRejected":
      return { key: "diagnostic-report:errors.path_rejected" };
    case "ReportFailed":
    // DGR-044A — only the start-up failure report refuses this way; never sent here.
    case "NoStartupFailure":
      return { key: "diagnostic-report:errors.report_failed" };
  }
}
