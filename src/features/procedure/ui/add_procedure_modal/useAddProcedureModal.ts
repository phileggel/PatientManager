import { useCallback, useEffect, useMemo, useState } from "react";
import { flushSync } from "react-dom";
import type { Patient, Procedure } from "@/bindings";
import { useCacheStore } from "@/infra/cache/store";
import { logger } from "@/infra/logger";
import { toThousandths } from "@/ui/format/amount";
import { soundService } from "@/ui/sound/soundService";
import * as gateway from "../../api/gateway";
import { usePatientItems } from "../../hooks/usePatientItems";
import { useProcedureRefusal } from "../../hooks/useProcedureRefusal";
import { formatFundLabel } from "../../model";
import { setLastTypeId } from "./lastTypeStore";
import { useNewPatient } from "./useNewPatient";
import { useProcedureEntry } from "./useProcedureEntry";

const TAG = "[useAddProcedureModal]";

export const PATIENT_FIELD_ID = "procedure-form-patient";

/** What the window asks first: what was sent, the procedures of that day, the button pressed. */
interface SecondProcedure {
  sent: ReturnType<typeof useProcedureEntry>["entry"];
  recorded: Procedure[];
  isLast: boolean;
}

export const BACK_TO_ENTRY_ID = "procedure-form-second-back";

const focusPatient = () => document.getElementById(PATIENT_FIELD_ID)?.focus();

interface UseAddProcedureModalOptions {
  /** Called after each procedure added, the window still open or not. */
  onAdded: (procedure: Procedure) => void;
  /** Told whether an addition closes the window: its message is then the caller's to show. */
  onClose: (isJustAdded: boolean) => void;
}

/**
 * The window that adds procedures, one after the other (PRC). It is mounted when the window
 * opens: each opening starts from its own starting values.
 */
export function useAddProcedureModal({ onAdded, onClose }: UseAddProcedureModalOptions) {
  const patients = useCacheStore((state) => state.patients);
  const funds = useCacheStore((state) => state.funds);
  const procedureTypes = useCacheStore((state) => state.procedureTypes);

  const { entry, chooseFund, startNext, ...typed } = useProcedureEntry(procedureTypes);
  const [lastAdded, setLastAdded] = useState<Procedure | null>(null);
  const [second, setSecond] = useState<SecondProcedure | null>(null);
  const { loading, fieldErrors, clearFieldError, send } = useProcedureRefusal();

  useEffect(() => {
    logger.info(`${TAG} Mounted`);
  }, []);

  const choosePatient = useCallback(
    (patient: Patient) => {
      const next = typed.choosePatient(patient);
      clearFieldError("patientId");
      // #606 — a proposed value answers the message under its field.
      if (next.typeId) clearFieldError("procedureTypeId");
      if (next.amount !== null) clearFieldError("billedAmount");
    },
    [typed.choosePatient, clearFieldError],
  );

  const creation = useNewPatient(choosePatient);

  // PRC-024 — at the opening, and when a window opened over this one gives way to it. The
  // question's own focus is on the answer that saves nothing.
  useEffect(() => {
    if (second) document.getElementById(BACK_TO_ENTRY_ID)?.focus();
    else if (!creation.form.open) focusPatient();
  }, [creation.form.open, second]);

  const handlePatientChange = useCallback(
    (id: string) => {
      const patient = patients.find((p) => p.id === id);
      if (patient) choosePatient(patient);
    },
    [patients, choosePatient],
  );

  const handleTypeChange = useCallback(
    (id: string) => {
      const next = typed.chooseType(id);
      clearFieldError("procedureTypeId");
      if (next.amount !== null) clearFieldError("billedAmount");
    },
    [typed.chooseType, clearFieldError],
  );

  const handleDateChange = useCallback(
    (date: string) => {
      typed.changeDate(date);
      clearFieldError("procedureDate");
    },
    [typed.changeDate, clearFieldError],
  );

  const handleAmountChange = useCallback(
    (amount: number | null, isUnread: boolean) => {
      typed.changeAmount(amount, isUnread);
      clearFieldError("billedAmount");
    },
    [typed.changeAmount, clearFieldError],
  );

  /** Adds the procedure `sent`; `isLast` closes the window then, else it waits for the next one. */
  const add = useCallback(
    async (sent: SecondProcedure["sent"], isLast: boolean, isConfirmed: boolean) => {
      if (loading) return;
      const added = await send(
        () =>
          gateway.addProcedure(
            sent.patientId,
            sent.fundId || null,
            sent.typeId,
            sent.date,
            toThousandths(sent.amount),
            sent.expectedPaymentMethod,
            isConfirmed,
          ),
        (refusal) => {
          if (refusal.code !== "DayAlreadyHasProcedure") return false;
          setSecond({ sent, recorded: refusal.recorded, isLast });
          return true;
        },
      );
      if (!added) return;
      logger.info(`${TAG} Procedure added`, { id: added.id });
      setLastTypeId(added.procedure_type_id);
      onAdded(added);
      if (isLast) {
        onClose(true);
        return;
      }
      // PRC-036 — the window says it by a line, not by a message.
      soundService.play("saved");
      // The next procedure's fields are new ones: in the page before the focus goes to them.
      flushSync(() => {
        setLastAdded(added);
        startNext(added);
      });
      focusPatient();
    },
    [loading, send, onAdded, onClose, startNext],
  );

  const confirmSecond = useCallback(async () => {
    if (!second) return;
    setSecond(null);
    await add(second.sent, second.isLast, true);
  }, [second, add]);

  const patientItems = usePatientItems(patients);
  const fundItems = useMemo(
    () =>
      funds
        .toSorted((a, b) => a.fund_identifier.localeCompare(b.fund_identifier))
        .map((fund) => ({ ...fund, label: formatFundLabel(fund) })),
    [funds],
  );
  const nameOf = (patientId: string) => patients.find((p) => p.id === patientId)?.name ?? "—";
  const typeOf = (procedure: Procedure) =>
    procedureTypes.find((type) => type.id === procedure.procedure_type_id)?.name ?? "—";
  const added = lastAdded && {
    id: lastAdded.id,
    patient: nameOf(lastAdded.patient_id),
    type: typeOf(lastAdded),
    date: lastAdded.procedure_date,
    amount: lastAdded.billed_amount,
  };

  return {
    patientItems,
    fundItems,
    procedureTypes,
    entry,
    /** What the last addition recorded, said until the next one (PRC-036). */
    added,
    loading,
    fieldErrors,
    handlePatientChange,
    handleFundChange: chooseFund,
    handleTypeChange,
    handleDateChange,
    handleAmountChange,
    handlePaymentMethodChange: typed.choosePaymentMethod,
    addAndContinue: () => add(entry, false, false),
    addAndClose: () => add(entry, true, false),
    /** The question asked before a second procedure on one day (PRO-350), or null. */
    second: second && {
      patient: nameOf(second.sent.patientId),
      date: second.sent.date,
      recorded: second.recorded.map((procedure) => ({
        id: procedure.id,
        type: typeOf(procedure),
        amount: procedure.billed_amount,
        fund: funds.find((fund) => fund.id === procedure.fund_id) ?? null,
        status: procedure.payment_status,
      })),
    },
    confirmSecond,
    goBackToEntry: () => setSecond(null),
    creation,
  };
}
