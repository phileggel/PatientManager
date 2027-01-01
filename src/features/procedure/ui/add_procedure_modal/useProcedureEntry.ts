import { useCallback, useState } from "react";
import type { ExpectedPaymentMethod, Patient, Procedure, ProcedureType } from "@/bindings";
import { RESERVED_PROCEDURE_TYPE_ID } from "@/infra/cache/store";
import { toEuros } from "@/ui/format/amount";
import { todayIsoDate } from "@/ui/format/formatters";
import { getLastTypeId } from "./lastTypeStore";

interface ProcedureEntry {
  patientId: string;
  fundId: string;
  isFundTyped: boolean;
  typeId: string;
  isTypeTyped: boolean;
  /** The type proposed before any patient was chosen, for a patient with none (PRC-031). */
  startTypeId: string;
  date: string;
  /** In euros; null while the field holds no number. */
  amount: number | null;
  /** `chosen_type`: the default amount of a type the user chose, which a patient leaves. */
  amountOrigin: "proposed" | "chosen_type" | "typed";
  /** NUM-012 — the text typed is no amount: the field is not empty, nothing is proposed over it. */
  isAmountUnread: boolean;
  expectedPaymentMethod: ExpectedPaymentMethod;
}

function startingEntry(date: string, typeId: string): ProcedureEntry {
  return {
    patientId: "",
    fundId: "",
    isFundTyped: false,
    typeId,
    isTypeTyped: false,
    startTypeId: typeId,
    date,
    amount: null,
    amountOrigin: "proposed",
    isAmountUnread: false,
    expectedPaymentMethod: "FUND",
  };
}

/** At the opening: today, and the last type used here unless it is gone or reserved. */
function openingEntry(
  today: string,
  lastTypeId: string | null,
  types: ProcedureType[],
): ProcedureEntry {
  const last = types.find((type) => type.id === lastTypeId);
  return startingEntry(today, last && last.id !== RESERVED_PROCEDURE_TYPE_ID ? last.id : "");
}

/** After a procedure is added: its date and its type, for the next patient. */
function nextEntry(added: Procedure): ProcedureEntry {
  return startingEntry(added.procedure_date, added.procedure_type_id);
}

const isAmountEmpty = (entry: ProcedureEntry) => entry.amount === null && !entry.isAmountUnread;

const defaultAmount = (typeId: string, types: ProcedureType[]) =>
  toEuros(types.find((type) => type.id === typeId)?.default_amount ?? null);

function withPatient(
  entry: ProcedureEntry,
  patient: Patient,
  types: ProcedureType[],
): ProcedureEntry {
  const next = { ...entry, patientId: patient.id };
  if (!entry.isFundTyped || !entry.fundId) {
    next.fundId = patient.latest_fund ?? "";
    next.isFundTyped = false;
  }
  if (!entry.isTypeTyped || !entry.typeId) {
    const latest = types.find((type) => type.id === patient.latest_procedure_type);
    next.typeId = latest?.id ?? entry.startTypeId;
    next.isTypeTyped = false;
  }
  if (entry.amountOrigin === "proposed" || isAmountEmpty(entry)) {
    next.amount = toEuros(patient.latest_procedure_amount) ?? defaultAmount(next.typeId, types);
    next.amountOrigin = "proposed";
  }
  return next;
}

function withFund(entry: ProcedureEntry, fundId: string): ProcedureEntry {
  return { ...entry, fundId, isFundTyped: true };
}

function withType(entry: ProcedureEntry, typeId: string, types: ProcedureType[]): ProcedureEntry {
  const next = { ...entry, typeId, isTypeTyped: true };
  const amount = defaultAmount(typeId, types);
  if (amount === null || (entry.amountOrigin === "typed" && !isAmountEmpty(entry))) return next;
  return { ...next, amount, amountOrigin: "chosen_type" };
}

function withAmount(
  entry: ProcedureEntry,
  amount: number | null,
  isAmountUnread: boolean,
): ProcedureEntry {
  return { ...entry, amount, isAmountUnread, amountOrigin: "typed" };
}

/**
 * The procedure being typed in the window that adds one: what the window proposes, and what
 * the user typed (PRC-020 to PRC-034). A proposed value gives way to the next proposal; a
 * typed one stays. What fills several fields at once returns the entry it makes.
 */
export function useProcedureEntry(types: ProcedureType[]) {
  const [entry, setEntry] = useState(() => openingEntry(todayIsoDate(), getLastTypeId(), types));

  const choosePatient = useCallback(
    (patient: Patient) => {
      const next = withPatient(entry, patient, types);
      setEntry(next);
      return next;
    },
    [entry, types],
  );
  const chooseType = useCallback(
    (typeId: string) => {
      const next = withType(entry, typeId, types);
      setEntry(next);
      return next;
    },
    [entry, types],
  );
  const chooseFund = useCallback(
    (fundId: string) => setEntry((prev) => withFund(prev, fundId)),
    [],
  );
  const changeDate = useCallback((date: string) => setEntry((prev) => ({ ...prev, date })), []);
  const changeAmount = useCallback(
    (amount: number | null, isUnread: boolean) =>
      setEntry((prev) => withAmount(prev, amount, isUnread)),
    [],
  );
  const choosePaymentMethod = useCallback(
    (expectedPaymentMethod: ExpectedPaymentMethod) =>
      setEntry((prev) => ({ ...prev, expectedPaymentMethod })),
    [],
  );
  const startNext = useCallback((added: Procedure) => setEntry(nextEntry(added)), []);

  return {
    entry,
    choosePatient,
    chooseType,
    chooseFund,
    changeDate,
    changeAmount,
    choosePaymentMethod,
    startNext,
  };
}
