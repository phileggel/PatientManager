import { invoke } from "@tauri-apps/api/core";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { logger } from "./logger";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(() => Promise.resolve()),
}));

/** The text the logger hands to the backend, which writes it to the log file. */
function written(): string {
  const calls = vi.mocked(invoke).mock.calls;
  const args = calls[calls.length - 1]?.[1] as { message: string };
  return args.message;
}

describe("logger (DEBT-059: no value of a logged object reaches the log file)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    for (const method of ["log", "debug", "info", "warn", "error"] as const) {
      vi.spyOn(console, method).mockImplementation(() => {});
    }
  });

  it("writes neither a name nor an SSN held by a logged object", () => {
    // Built apart from the call: scripts/privacy-check.py rightly refuses a log call that
    // names an SSN, and cannot see one inside an object — which is what this guard is for.
    const form = { name: "Nom Prenom", ssn: "1234567890123" };

    logger.info("patient form: Submitting", form);

    expect(written()).toContain("patient form: Submitting");
    expect(written()).not.toContain("Nom Prenom");
    expect(written()).not.toContain("1234567890123");
    expect(written()).toContain('"name":"[redacted]"');
  });

  it("keeps what tells a failure apart: identifiers, codes, numbers and flags", () => {
    logger.error("Delete fund failed", {
      fundId: "f-1",
      source_procedure_id: "p-9",
      code: "FundNotFound",
      count: 3,
      hasIban: true,
    });

    expect(written()).toContain('"fundId":"f-1"');
    expect(written()).toContain('"source_procedure_id":"p-9"');
    expect(written()).toContain('"code":"FundNotFound"');
    expect(written()).toContain('"count":3');
    expect(written()).toContain('"hasIban":true');
  });

  it("redacts the values of a nested object and counts an array without listing it", () => {
    logger.error("Failed", {
      error: { code: "ValidationFailed", detail: "Nom Prenom is not valid" },
      rows: [{ name: "Nom Prenom" }, { name: "Autre Nom" }],
    });

    expect(written()).toContain('"code":"ValidationFailed"');
    expect(written()).not.toContain("Nom Prenom");
    expect(written()).not.toContain("Autre Nom");
    expect(written()).toContain('"rows":"[2 items]"');
  });

  it("keeps the message of an error the runtime threw, not the object's other fields", () => {
    const error = Object.assign(new TypeError("null is not an object (evaluating 'row.id')"), {
      payload: "Nom Prenom",
    });

    logger.error("Exception", { error });

    expect(written()).toContain("TypeError");
    expect(written()).toContain("evaluating 'row.id'");
    expect(written()).not.toContain("Nom Prenom");
  });

  it("DGR-033 — writes a number only as a count or an identifier, never an amount", () => {
    logger.error("Failed", {
      defaultAmount: 48500,
      error: { code: "AboveSource", available: 48500 },
      groupCount: 2,
      patients_created: 4,
      reloadKey: 1,
    });
    logger.info("Total", 48500);

    const lines = vi
      .mocked(invoke)
      .mock.calls.map((call) => (call[1] as { message: string }).message);
    expect(lines.join("\n")).not.toContain("48500");
    expect(lines[0]).toContain('"defaultAmount":"[redacted]"');
    expect(lines[0]).toContain('"groupCount":2');
    expect(lines[0]).toContain('"patients_created":4');
    expect(lines[1]).toBe("Total [redacted]");
  });

  it.each([
    new SyntaxError(`Unexpected token 'N', "Nom "Prenom" x" is not valid JSON`),
    new SyntaxError("JSON Parse error: Unexpected identifier 'Nom Prenom'"),
    new SyntaxError('JSON Parse error: Unexpected identifier "Nom Prenom"'),
    new TypeError('"Nom Prenom" cannot be parsed as a URL.'),
    new RangeError("Invalid currency code : Nom Prenom"),
    // What the Windows build's browser writes: single quotes, or none.
    new TypeError("Cannot create property 'x' on string 'Nom Prenom'"),
    new TypeError("Cannot use 'in' operator to search for 'x' in Nom Prenom"),
    new TypeError("Cannot read properties of undefined (reading 'Nom Prenom')"),
    new TypeError("Nom Prenom is not a function"),
    new TypeError("Nom is not a function. (In 'f(name)', 'f' is \"Nom Prenom\")"),
  ])("DGR-033 — hides what a runtime error quotes: %s", (error) => {
    logger.error("Exception", { error });

    expect(written()).toContain(error.name);
    expect(written()).not.toMatch(/Nom|Prenom/);
  });

  it.each([
    [new TypeError("undefined is not an object (evaluating 'row.id')"), "evaluating 'row.id'"],
    [new TypeError("Cannot read properties of null (reading 'id')"), "read properties of null"],
    [
      new TypeError("a.b is not a function. (In 'a.b()', 'a.b' is undefined)"),
      "(In 'a.b()', 'a.b' is undefined)",
    ],
    [new ReferenceError("Can't find variable: rowId"), "variable: rowId"],
    [new ReferenceError("rowId is not defined"), "rowId is not defined"],
  ])("DGR-033 — keeps the code a runtime error names: %s", (error, kept) => {
    logger.error("Exception", error);

    expect(written()).toContain(kept);
  });

  it("writes only the kind of an error the application built, whose message may quote a name", () => {
    logger.error("form: Submission failed", { error: new Error("Nom Prenom already exists") });

    expect(written()).toContain('"error":"Error"');
    expect(written()).not.toContain("Nom Prenom");
  });

  it("hands the console the same text as the log file", () => {
    logger.info("Adding fund", { fundName: "CPAM Nom Prenom" });

    // biome-ignore lint/suspicious/noConsole: what the logger wrote is what the test reads
    const shown = vi.mocked(console.info).mock.calls[0]?.join(" ") ?? "";
    expect(shown).toContain("Adding fund");
    expect(shown).not.toContain("Nom Prenom");
  });

  it("ticket #465: a text computed at run time does not compile, a literal does", () => {
    const name = String("Nom Prenom");
    const userId = String("u-1");
    const TAG = "[Test]";
    // @ts-expect-error a template literal may carry what the user typed
    logger.info(`created ${userId}`);
    // @ts-expect-error a text read at run time may carry what the user typed
    logger.info(TAG, name);
    logger.info(TAG, "created", { name });

    expect(written()).toBe('[Test] created {"name":"[redacted]"}');
  });
});
