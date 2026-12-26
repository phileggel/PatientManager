import { describe, expect, it } from "vitest";
import { buildLeftOutSection, buildReadingWarningsSection } from "./noteSectionsPresenter";
import { toReadingWarnings } from "./readingWarningsPresenter";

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

describe("buildReadingWarningsSection (FPR-060 to FPR-063)", () => {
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
      [],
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

  it("FPA-020A: a group left out whose total does not match is in both sections", () => {
    const group = {
      fund_label: "CPAM 75",
      fund_full_name: "CPAM 75",
      payment_date: "2026-03-12",
      total_amount: -76800,
      is_read: true,
      is_total_valid: false,
      lines_total: -60000,
      lines: [],
    };
    const warnings = toReadingWarnings({
      groups: [group],
      unparsed_line_count: 0,
      unparsed_lines: [],
      unclosed_dates: null,
    });

    for (const section of [
      buildLeftOutSection([group], "fr", t),
      buildReadingWarningsSection(warnings, [], "fr", t),
    ]) {
      expect(section?.rows).toEqual([expect.stringContaining("CPAM 75")]);
    }
  });

  it("test_662_fpr_061_only_the_parts_with_something_to_list", () => {
    const onlyUnparsed = buildReadingWarningsSection(
      { mismatched: [], unparsedCount: 1, samples: ["l"] },
      [],
      "fr",
      t,
    );
    expect(onlyUnparsed?.rows).toEqual(['print.section4.unparsed:{"count":1}', "l"]);
    expect(buildReadingWarningsSection(null, [], "fr", t)).toBeNull();
  });

  it("FPR-063: the groups that could not be read come first, each with its values", () => {
    const unread = [
      { fund_label: "Mutuelle générale", payment_date: "2026-05-02", total_amount: 60000 },
      { fund_label: "MGEN PARIS", payment_date: "2026-05-04", total_amount: 1000 },
    ];
    const unreadRows = [
      'print.section4.unread:{"count":2}',
      'print.section4.unread_row:{"fund":"Mutuelle générale","date":"02/05/2026","stated":"60,00 €"}',
      'print.section4.unread_row:{"fund":"MGEN PARIS","date":"04/05/2026","stated":"1,00 €"}',
    ];
    const rows = (warnings: Parameters<typeof buildReadingWarningsSection>[0]) =>
      buildReadingWarningsSection(warnings, unread, "fr", t)?.rows.map((row) =>
        row.replace(/\s/g, " "),
      );

    expect(rows(null)).toEqual(unreadRows);
    expect(rows({ mismatched: [], unparsedCount: 1, samples: ["l"] })).toEqual([
      ...unreadRows,
      'print.section4.unparsed:{"count":1}',
      "l",
    ]);
  });
});
