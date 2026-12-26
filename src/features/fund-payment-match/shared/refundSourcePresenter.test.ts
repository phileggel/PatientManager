import { describe, expect, it } from "vitest";
import { refundSource, takenBackIssue, takenBackLine } from "./__fixtures__/refundSources";
import {
  buildNotFoundCorrection,
  buildRefundLinkCorrection,
  buildRefundLinkKey,
  correctionKeysForMatch,
} from "./correctionPresenter";
import { chosenRefundSource, hasRefundSource, offeredRefundSources } from "./refundSourcePresenter";

const source = refundSource();
const staged = new Map([
  [buildRefundLinkKey(takenBackLine(1)), buildRefundLinkCorrection(takenBackLine(1), source)],
]);

describe("the sources offered for a negative line (REF-251)", () => {
  it("FPA-S8: a source linked to one line is no longer offered for another", () => {
    const other = refundSource({ procedure_id: "paid-2" });
    const second = takenBackIssue(2, { exact: [source], nearby: [other] }).data;

    expect(offeredRefundSources(second, staged)).toEqual({ exact: [], nearby: [other] });
    expect(hasRefundSource(second, staged)).toBe(true);
    expect(hasRefundSource(takenBackIssue(2).data, staged)).toBe(false);
  });

  it("the line linked to it keeps its own source", () => {
    const { pdf_line, refund_sources } = takenBackIssue(1).data;

    expect(offeredRefundSources(takenBackIssue(1).data, staged)).toEqual(refund_sources);
    expect(chosenRefundSource(pdf_line, refund_sources, staged)).toEqual(source);
  });

  it("a line created with no link has no source chosen", () => {
    const { pdf_line, refund_sources } = takenBackIssue(1).data;
    const created = new Map([["CreateProcedure-1", buildNotFoundCorrection(pdf_line)]]);

    expect(chosenRefundSource(pdf_line, refund_sources, created)).toBeUndefined();
  });

  it("PDM-062: the link is one of the keys a change of mind clears", () => {
    expect(correctionKeysForMatch(takenBackIssue(1), new Set())).toContain("LinkRefund-1");
  });
});
