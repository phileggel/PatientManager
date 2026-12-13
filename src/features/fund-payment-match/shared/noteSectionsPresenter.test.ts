import { describe, expect, it } from "vitest";
import { buildLeftOutSection, buildReadingWarningsSection } from "./noteSectionsPresenter";

describe("buildLeftOutSection (FPR-050, FPR-051)", () => {
  const t = (key: string) => key;

  it("ticket #595: lists each group left out, in the order of the PDF, with its values", () => {
    const section = buildLeftOutSection(
      [
        { fund_label: "CPAM 75", payment_date: "2026-03-12", total_amount: -76800 },
        { fund_label: "MSA", payment_date: "2026-03-14", total_amount: 0 },
      ],
      "fr",
      t,
    );

    expect(section?.heading).toBe("print.section3.heading");
    expect(section?.note).toBe("print.section3.note");
    expect(section?.rows.map((row) => row.replace(/\s/g, " "))).toEqual([
      "CPAM 75 | 12/03/2026 | -76,80 €",
      "MSA | 14/03/2026 | 0,00 €",
    ]);
  });

  it("ticket #595: with no group left out, the section is omitted", () => {
    expect(buildLeftOutSection([], "fr", t)).toBeNull();
  });
});

describe("buildReadingWarningsSection (FPR-060 to FPR-062)", () => {
  const t = (key: string, params?: Record<string, unknown>) =>
    params ? `${key}:${JSON.stringify(params)}` : key;

  it("test_662_lists_the_groups_then_the_count_then_the_samples", () => {
    const section = buildReadingWarningsSection(
      {
        mismatched: [
          {
            fundLabel: "MGEN 075",
            paymentDate: "2026-11-14",
            statedTotal: 184500,
            linesSum: 161500,
          },
        ],
        unparsedCount: 2,
        samples: ["14/11/26 931 ACTE\u0007", "x".repeat(2000), "NEL\u0085"],
      },
      "fr",
      t,
    );

    expect(section?.heading).toBe("print.section4.heading");
    expect(section?.note).toBe("print.section4.note");
    expect(section?.rows[0]?.replace(/\s/g, " ")).toBe(
      'print.section4.mismatched_row:{"fund":"MGEN 075","date":"14/11/2026","stated":"184,50 €","sum":"161,50 €"}',
    );
    expect(section?.rows[1]).toBe('print.section4.unparsed:{"count":2}');
    expect(section?.rows[2]).toBe("14/11/26 931 ACTE ");
    expect(section?.rows[3]?.length).toBe(90);
    expect(section?.rows[4]).toBe("NEL ");
  });

  it("test_662_fpr_061_only_the_parts_with_something_to_list", () => {
    const onlyUnparsed = buildReadingWarningsSection(
      { mismatched: [], unparsedCount: 1, samples: ["l"] },
      "fr",
      t,
    );
    expect(onlyUnparsed?.rows).toEqual(['print.section4.unparsed:{"count":1}', "l"]);
    expect(buildReadingWarningsSection(null, "fr", t)).toBeNull();
  });
});
