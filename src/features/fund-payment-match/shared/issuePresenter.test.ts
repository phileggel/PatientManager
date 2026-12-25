import { describe, expect, it } from "vitest";
import type { AnomalyType, ReconciliationMatch } from "@/bindings";
import { NO_SOURCES } from "./__fixtures__/refundSources";
import { sortIssuesByPriority } from "./issuePresenter";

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

describe("sortIssuesByPriority", () => {
  it("puts TooManyMatchIssue first, then others by line_index", () => {
    const matches: ReconciliationMatch[] = [
      {
        type: "TooManyMatchIssue",
        data: { pdf_line: makePdfLine(3), candidate_ids: ["a", "b"] },
      } as ReconciliationMatch,
      {
        type: "SingleMatchIssue",
        data: { pdf_line: makePdfLine(1), db_match: makeDbMatch("p1") },
      } as ReconciliationMatch,
      {
        type: "NotFoundIssue",
        data: {
          pdf_line: makePdfLine(0),
          nearby_candidates: [],
          ssn_holder: null,
          refund_sources: NO_SOURCES,
        },
      } as ReconciliationMatch,
      {
        type: "GroupMatchIssue",
        data: { pdf_line: makePdfLine(2), db_matches: [makeDbMatch("p2")] },
      } as ReconciliationMatch,
    ];

    const sorted = sortIssuesByPriority(matches);

    expect(sorted[0]?.type).toBe("TooManyMatchIssue"); // blocking: always first
    expect(sorted[1]?.type).toBe("NotFoundIssue"); // line_index 0
    expect(sorted[2]?.type).toBe("SingleMatchIssue"); // line_index 1
    expect(sorted[3]?.type).toBe("GroupMatchIssue"); // line_index 2
  });

  it("sorts multiple TooManyMatchIssue by line_index among themselves", () => {
    const matches: ReconciliationMatch[] = [
      {
        type: "TooManyMatchIssue",
        data: { pdf_line: makePdfLine(5), candidate_ids: ["a"] },
      } as ReconciliationMatch,
      {
        type: "TooManyMatchIssue",
        data: { pdf_line: makePdfLine(2), candidate_ids: ["b"] },
      } as ReconciliationMatch,
      {
        type: "NotFoundIssue",
        data: {
          pdf_line: makePdfLine(0),
          nearby_candidates: [],
          ssn_holder: null,
          refund_sources: NO_SOURCES,
        },
      } as ReconciliationMatch,
    ];

    const sorted = sortIssuesByPriority(matches);

    expect(sorted[0]?.type).toBe("TooManyMatchIssue"); // line_index 2
    expect(sorted[0]?.data.pdf_line.line_index).toBe(2);
    expect(sorted[1]?.type).toBe("TooManyMatchIssue"); // line_index 5
    expect(sorted[1]?.data.pdf_line.line_index).toBe(5);
    expect(sorted[2]?.type).toBe("NotFoundIssue");
  });

  it("excludes PerfectSingleMatch and PerfectGroupMatch", () => {
    const matches: ReconciliationMatch[] = [
      {
        type: "PerfectSingleMatch",
        data: { pdf_line: makePdfLine(0), db_match: makeDbMatch("p0") },
      } as ReconciliationMatch,
      {
        type: "PerfectGroupMatch",
        data: { pdf_line: makePdfLine(1), db_matches: [makeDbMatch("p1")] },
      } as ReconciliationMatch,
      {
        type: "SingleMatchIssue",
        data: { pdf_line: makePdfLine(2), db_match: makeDbMatch("p2") },
      } as ReconciliationMatch,
    ];

    const sorted = sortIssuesByPriority(matches);

    expect(sorted).toHaveLength(1);
    expect(sorted[0]?.type).toBe("SingleMatchIssue");
  });

  it("returns empty array when only perfect matches", () => {
    const matches: ReconciliationMatch[] = [
      {
        type: "PerfectSingleMatch",
        data: { pdf_line: makePdfLine(0), db_match: makeDbMatch("p0") },
      } as ReconciliationMatch,
    ];
    expect(sortIssuesByPriority(matches)).toHaveLength(0);
  });

  it("does not mutate the original array", () => {
    const matches: ReconciliationMatch[] = [
      {
        type: "SingleMatchIssue",
        data: { pdf_line: makePdfLine(0), db_match: makeDbMatch("p0") },
      } as ReconciliationMatch,
      {
        type: "TooManyMatchIssue",
        data: { pdf_line: makePdfLine(1), candidate_ids: ["a"] },
      } as ReconciliationMatch,
    ];
    const original = [...matches];
    sortIssuesByPriority(matches);
    expect(matches[0]?.type).toBe(original[0]?.type);
  });
});
