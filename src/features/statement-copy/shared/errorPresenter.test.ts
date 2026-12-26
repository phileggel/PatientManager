import { describe, expect, it } from "vitest";
import type { StatementCopyError } from "@/bindings";
import i18n from "@/i18n/config";
import { formatStatementCopyError } from "./errorPresenter";

describe("formatStatementCopyError", () => {
  it.each<StatementCopyError>([
    { code: "HomeUnresolved" },
    { code: "PdfPathRejected" },
    { code: "PdfExtractionFailed" },
    { code: "PathRejected" },
    { code: "CopyFailed" },
    { code: "DatabaseError" },
    { code: "NothingToCopy" },
    { code: "HoldsRealData", places: [] },
  ])("$code has a message in both languages", (error) => {
    const { key } = formatStatementCopyError(error);
    expect(i18n.exists(key, { lng: "fr" })).toBe(true);
    expect(i18n.exists(key, { lng: "en" })).toBe(true);
  });
});
