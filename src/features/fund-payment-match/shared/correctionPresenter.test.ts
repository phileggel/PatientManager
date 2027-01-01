import { describe, expect, it } from "vitest";
import type { AnomalyType, NormalizedPdfLine, ReconciliationMatch } from "@/bindings";
import { NO_SOURCES } from "./__fixtures__/refundSources";
import {
  buildAutoCorrection,
  buildCorrectionKey,
  buildDisputeCorrection,
  buildDisputeKey,
  buildLinkProcedureCorrection,
  buildLinkProcedureKey,
  buildNotFoundCorrection,
  buildNotFoundKey,
  correctionKeysForMatch,
} from "./correctionPresenter";

const makePdfLine = (index: number) => ({
  line_index: index,
  payment_date: "2025-05-01",
  invoice_number: `${index}`,
  fund_name: "CPAM",
  patient_name: "Test",
  ssn: "1234567890123",
  nature: "SF",
  procedure_start_date: "2025-05-01",
  procedure_end_date: "2025-05-01",
  is_period: false,
  amount: 10000,
});

const makeDbMatch = (id: string) => ({
  procedure_id: id,
  procedure_date: "2025-05-01",
  fund_id: "fund-1",
  amount: 10000,
  anomalies: [] as AnomalyType[],
});

// ─── Key builders ─────────────────────────────────────────────────────────────

describe("key builders", () => {
  it("buildCorrectionKey combines anomaly and procedureId", () => {
    expect(buildCorrectionKey("AmountMismatch", "p-1")).toBe("AmountMismatch-p-1");
  });

  it("buildNotFoundKey uses line_index", () => {
    const line = { line_index: 3 } as NormalizedPdfLine;
    expect(buildNotFoundKey(line)).toBe("CreateProcedure-3");
  });

  it("buildLinkProcedureKey scopes the key by line index and procedureId (#61)", () => {
    expect(buildLinkProcedureKey(0, "p-42")).toBe("LinkProcedure-0-p-42");
    // Same procedure under a different line yields a distinct key, so linking
    // it for one line never marks a sibling line resolved.
    expect(buildLinkProcedureKey(1, "p-42")).toBe("LinkProcedure-1-p-42");
  });

  it("buildDisputeKey uses procedureId", () => {
    expect(buildDisputeKey("p-99")).toBe("DisputeAmount-p-99");
  });
});

// ─── Correction factories ─────────────────────────────────────────────────────

const line = makePdfLine(0);
const dbMatch = makeDbMatch("p-1");

describe("buildAutoCorrection", () => {
  it("builds AmountMismatch correction with pdf_amount from pdfLine", () => {
    const result = buildAutoCorrection("AmountMismatch", line, dbMatch);
    expect(result).toEqual({ AmountMismatch: { procedure_id: "p-1", pdf_amount: 10000 } });
  });

  it("builds AmountMismatch correction with customAmount override", () => {
    const result = buildAutoCorrection("AmountMismatch", line, dbMatch, 99000);
    expect(result).toEqual({ AmountMismatch: { procedure_id: "p-1", pdf_amount: 99000 } });
  });

  it("builds FundMismatch correction", () => {
    const result = buildAutoCorrection("FundMismatch", line, dbMatch);
    expect(result).toEqual({ FundMismatch: { procedure_id: "p-1", pdf_fund_label: "CPAM" } });
  });

  it("builds DateMismatch correction", () => {
    const result = buildAutoCorrection("DateMismatch", line, dbMatch);
    expect(result).toEqual({ DateMismatch: { procedure_id: "p-1", pdf_date: "2025-05-01" } });
  });

  it("throws for unknown anomaly type", () => {
    expect(() => buildAutoCorrection("Unknown", line, dbMatch)).toThrow(
      "Unknown anomaly type: Unknown",
    );
  });
});

describe("buildLinkProcedureCorrection", () => {
  it("builds LinkProcedure correction from candidate and pdfLine", () => {
    const candidate = { procedure_id: "p-2" } as Parameters<typeof buildLinkProcedureCorrection>[0];
    const result = buildLinkProcedureCorrection(candidate, line);
    expect(result).toEqual({
      LinkProcedure: {
        line_index: 0,
        procedure_id: "p-2",
        pdf_ssn: "1234567890123",
        pdf_fund_label: "CPAM",
        pdf_amount: 10000,
        payment_date: "2025-05-01",
      },
    });
  });
});

describe("buildDisputeCorrection", () => {
  it("builds DisputeAmount correction", () => {
    expect(buildDisputeCorrection("p-3", 20000)).toEqual({
      DisputeAmount: { procedure_id: "p-3", paid_amount: 20000 },
    });
  });
});

describe("buildNotFoundCorrection", () => {
  it("builds CreateProcedure correction from pdfLine", () => {
    const result = buildNotFoundCorrection(line);
    expect(result).toEqual({
      CreateProcedure: {
        line_index: 0,
        ssn: "1234567890123",
        patient_name: "Test",
        procedure_date: "2025-05-01",
        billed_amount: 10000,
        pdf_fund_label: "CPAM",
      },
    });
  });
});

describe("correctionKeysForMatch", () => {
  it("returns per-anomaly + dispute keys for a SingleMatchIssue", () => {
    const match = {
      type: "SingleMatchIssue",
      data: {
        pdf_line: makePdfLine(0),
        db_match: { ...makeDbMatch("p1"), anomalies: ["AmountMismatch", "DateMismatch"] },
      },
    } as ReconciliationMatch;
    expect(correctionKeysForMatch(match, new Set())).toEqual([
      "AmountMismatch-p1",
      "DateMismatch-p1",
      "DisputeAmount-p1",
    ]);
  });

  it("returns create + per-candidate link keys for a NotFoundIssue", () => {
    const match = {
      type: "NotFoundIssue",
      data: {
        pdf_line: makePdfLine(2),
        refund_sources: NO_SOURCES,
        ssn_holder: null,
        nearby_candidates: [
          {
            procedure_id: "p-near",
            patient_name: "X",
            ssn: "1",
            procedure_date: "2025-05-01",
            fund_id: "fund-line",
            expected_payment_method: "FUND",
            amount: 1,
            gap: 0,
            differences: [],
            is_other_patients: false,
          },
        ],
      },
    } as ReconciliationMatch;
    expect(correctionKeysForMatch(match, new Set())).toEqual([
      "CreateProcedure-2",
      "LinkRefund-2",
      "LinkProcedure-2-p-near",
    ]);
  });

  it("returns deduped amount/dispute keys per match for a GroupMatchIssue", () => {
    const match = {
      type: "GroupMatchIssue",
      data: {
        pdf_line: makePdfLine(0),
        db_matches: [
          { ...makeDbMatch("p1"), anomalies: ["AmountMismatch"] },
          { ...makeDbMatch("p2"), anomalies: ["DateMismatch"] },
        ],
      },
    } as ReconciliationMatch;
    // p1's AmountMismatch appears via both the anomaly map and the always-staged
    // amount key — deduped to a single entry.
    expect(correctionKeysForMatch(match, new Set())).toEqual([
      "AmountMismatch-p1",
      "DisputeAmount-p1",
      "DateMismatch-p2",
      "AmountMismatch-p2",
      "DisputeAmount-p2",
    ]);
  });

  it("returns no keys for an unresolvable TooManyMatchIssue", () => {
    const match = {
      type: "TooManyMatchIssue",
      data: { pdf_line: makePdfLine(0), candidate_ids: ["a", "b"] },
    } as ReconciliationMatch;
    expect(correctionKeysForMatch(match, new Set())).toEqual([]);
  });
});
