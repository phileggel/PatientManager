import type { StatementCopyError } from "@/bindings";

/** The message of a copy that failed. Exhaustive over the union. */
export function formatStatementCopyError(err: StatementCopyError): { key: string } {
  switch (err.code) {
    case "HomeUnresolved":
      return { key: "statement-copy:errors.home_unresolved" };
    case "PdfPathRejected":
      return { key: "statement-copy:errors.pdf_path_rejected" };
    case "PdfExtractionFailed":
      return { key: "statement-copy:errors.pdf_extraction_failed" };
    case "PathRejected":
      return { key: "statement-copy:errors.path_rejected" };
    case "CopyFailed":
      return { key: "statement-copy:errors.copy_failed" };
    case "DatabaseError":
      return { key: "statement-copy:errors.database_error" };
    // The window shows these two in full (ASC-031, ASC-034).
    case "NothingToCopy":
      return { key: "statement-copy:nothing.title" };
    case "HoldsRealData":
      return { key: "statement-copy:refused.title" };
  }
}
