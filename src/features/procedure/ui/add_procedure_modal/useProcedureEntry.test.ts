import { act, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { makePatient } from "@/tests/patient.factory";
import { makeProcedure, makeProcedureType } from "@/tests/procedure.factory";
import { useProcedureEntry } from "./useProcedureEntry";

const TYPES = [
  makeProcedureType({ id: "consultation", name: "Consultation", default_amount: 45000 }),
  makeProcedureType({ id: "bilan", name: "Bilan", default_amount: 60000 }),
  makeProcedureType({ id: "import-pdf", name: "Import", default_amount: 0 }),
];

const known = makePatient({
  id: "known",
  latest_fund: "f1",
  latest_procedure_type: "bilan",
  latest_procedure_amount: 38000,
});
const unknown = makePatient({ id: "unknown" });

type Entry = ReturnType<typeof useProcedureEntry>;

beforeEach(() => {
  localStorage.clear();
  vi.useFakeTimers({ toFake: ["Date"], now: new Date(2026, 11, 28, 0, 5) });
});
afterEach(() => {
  vi.useRealTimers();
});

/** The entry once the user did each step, the window opened after `lastTypeId` was added. */
function entryAfter(lastTypeId: string | null, ...steps: ((typed: Entry) => unknown)[]) {
  if (lastTypeId) localStorage.setItem("procedure-last-type", lastTypeId);
  const { result } = renderHook(() => useProcedureEntry(TYPES));
  for (const step of steps) act(() => void step(result.current));
  const { patientId, fundId, typeId, date, amount } = result.current.entry;
  return { patientId, fundId, typeId, date, amount };
}
const patient = (chosen: typeof known) => (typed: Entry) => typed.choosePatient(chosen);
const fund = (id: string) => (typed: Entry) => typed.chooseFund(id);
const chosenType = (id: string) => (typed: Entry) => typed.chooseType(id);
const amount =
  (euros: number | null, isUnread = false) =>
  (typed: Entry) =>
    typed.changeAmount(euros, isUnread);

describe("the starting values", () => {
  it("PRC-020, PRC-021 — today, just after midnight too, and the last type added", () => {
    expect(entryAfter("consultation")).toEqual({
      patientId: "",
      fundId: "",
      typeId: "consultation",
      date: "2026-12-28",
      amount: null,
    });
  });

  it.each([
    ["none was ever added", null],
    ["it is deleted", "gone"],
    ["it is the reserved one", "import-pdf"],
  ])("PRC-021 — no type when %s", (_, lastTypeId) => {
    expect(entryAfter(lastTypeId).typeId).toBe("");
  });

  it("PRC-022, PRC-023 — the date and the type of the procedure added, both proposed, the rest empty", () => {
    const next = (typed: Entry) =>
      typed.startNext(
        makeProcedure({
          patient_id: "known",
          fund_id: "f1",
          procedure_type_id: "consultation",
          procedure_date: "2026-12-27",
          billed_amount: 60000,
        }),
      );

    expect(entryAfter(null, next)).toEqual({
      patientId: "",
      fundId: "",
      typeId: "consultation",
      date: "2026-12-27",
      amount: null,
    });
    expect(entryAfter(null, next, patient(known)).typeId).toBe("bilan");
  });
});

describe("what a patient proposes", () => {
  it("PRC-030 — the fund, the type and the amount last recorded, the date left alone", () => {
    expect(entryAfter("consultation", patient(known))).toEqual({
      patientId: "known",
      fundId: "f1",
      typeId: "bilan",
      date: "2026-12-28",
      amount: 38,
    });
  });

  it("PRC-031, PRC-032, PRC-033 — a patient with none: the type of the opening, its default amount, no fund", () => {
    expect(entryAfter("consultation", patient(known), patient(unknown))).toEqual({
      patientId: "unknown",
      fundId: "",
      typeId: "consultation",
      date: "2026-12-28",
      amount: 45,
    });
  });

  it("PRC-032 — no amount when no type is shown either", () => {
    expect(entryAfter(null, patient(unknown))).toMatchObject({ typeId: "", amount: null });
  });

  it("PRC-031 — a type recorded that is gone counts as none", () => {
    const gone = { ...known, latest_procedure_type: "gone" };

    expect(entryAfter("consultation", patient(gone))).toMatchObject({
      typeId: "consultation",
      amount: 38,
    });
  });

  it("PRC-030 — what was typed stays", () => {
    const typed = [fund("f2"), chosenType("consultation"), amount(52.5)];

    expect(entryAfter(null, ...typed, patient(known))).toMatchObject({
      fundId: "f2",
      typeId: "consultation",
      amount: 52.5,
    });
  });

  it("PRC-030 — a field emptied by the user is filled again", () => {
    const emptied = [fund(""), chosenType(""), amount(null)];

    expect(entryAfter("consultation", ...emptied, patient(known))).toMatchObject({
      fundId: "f1",
      typeId: "bilan",
      amount: 38,
    });
  });

  it("PRC-030 — the amount of a type the user chose stays", () => {
    expect(entryAfter(null, chosenType("consultation"), patient(known))).toMatchObject({
      typeId: "consultation",
      amount: 45,
    });
  });

  it("NUM-012 — a text that is no amount stays", () => {
    expect(entryAfter(null, amount(null, true), patient(known)).amount).toBeNull();
  });
});

describe("what a chosen type proposes", () => {
  it.each([
    ["an empty amount", []],
    ["a patient's amount", [patient(known)]],
    ["another type's amount", [chosenType("bilan")]],
  ])("PRC-034 — its default amount, in place of %s", (_, before) => {
    expect(entryAfter(null, ...before, chosenType("consultation")).amount).toBe(45);
  });

  it.each([
    ["an amount", amount(99), 99],
    ["a text that is no amount", amount(null, true), null],
  ])("PRC-034 — never in place of %s the user typed", (_, typed, kept) => {
    expect(entryAfter(null, typed, chosenType("bilan")).amount).toBe(kept);
  });

  it.each([
    ["no type", ""],
    ["an unknown type", "gone"],
  ])("leaves the amount alone for %s", (_, typeId) => {
    expect(entryAfter(null, patient(known), chosenType(typeId))).toMatchObject({
      typeId,
      amount: 38,
    });
  });
});
