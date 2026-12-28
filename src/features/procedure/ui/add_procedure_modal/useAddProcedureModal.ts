import { useCallback, useEffect, useMemo, useState } from "react";
import { flushSync } from "react-dom";
import { useTranslation } from "react-i18next";
import type { Patient, Procedure } from "@/bindings";
import { useCacheStore } from "@/infra/cache/store";
import { logger } from "@/infra/logger";
import { toastService } from "@/ui/components/snackbar";
import { toThousandths } from "@/ui/format/amount";
import * as gateway from "../../api/gateway";
import type { FormMessage } from "../../hooks/useCreateEntityForm";
import { usePatientItems } from "../../hooks/usePatientItems";
import { useProcedureRefusal } from "../../hooks/useProcedureRefusal";
import { newPatientMessages } from "../../shared/presenter";
import { setLastTypeId } from "./lastTypeStore";
import { useProcedureEntry } from "./useProcedureEntry";

const TAG = "[useAddProcedureModal]";

export const PATIENT_FIELD_ID = "procedure-form-patient";

const focusPatient = () => document.getElementById(PATIENT_FIELD_ID)?.focus();

const NO_NEW_PATIENT = { open: false, query: "" };

interface UseAddProcedureModalOptions {
  /** Called after each procedure added, the window still open or not. */
  onAdded: () => void;
  onClose: () => void;
}

/**
 * The window that adds procedures, one after the other (PRC). It is mounted when the window
 * opens: each opening starts from its own starting values.
 */
export function useAddProcedureModal({ onAdded, onClose }: UseAddProcedureModalOptions) {
  const { t } = useTranslation("procedure");
  const patients = useCacheStore((state) => state.patients);
  const funds = useCacheStore((state) => state.funds);
  const procedureTypes = useCacheStore((state) => state.procedureTypes);

  const { entry, chooseFund, startNext, ...typed } = useProcedureEntry(procedureTypes);
  const [lastAdded, setLastAdded] = useState<Procedure | null>(null);
  const [newPatient, setNewPatient] = useState(NO_NEW_PATIENT);
  const { loading, fieldErrors, clearFieldError, send } = useProcedureRefusal();

  useEffect(() => {
    logger.info(`${TAG} Mounted`);
  }, []);

  // PRC-024 — at the opening, and when the window that creates a patient gives way to this one.
  useEffect(() => {
    if (!newPatient.open) focusPatient();
  }, [newPatient.open]);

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

  const add = useCallback(async () => {
    if (loading) return null;
    const added = await send(() =>
      gateway.addProcedure(
        entry.patientId,
        entry.fundId || null,
        entry.typeId,
        entry.date,
        toThousandths(entry.amount),
      ),
    );
    if (!added) return null;
    logger.info(`${TAG} Procedure added`, { id: added.id });
    setLastTypeId(added.procedure_type_id);
    onAdded();
    return added;
  }, [loading, send, entry, onAdded]);

  const addAndContinue = useCallback(async () => {
    const added = await add();
    if (!added) return;
    // The next procedure's fields are new ones: in the page before the focus goes to them.
    flushSync(() => {
      setLastAdded(added);
      startNext(added);
    });
    focusPatient();
  }, [add, startNext]);

  const addAndClose = useCallback(async () => {
    if (!(await add())) return;
    toastService.show("success", t("state.added"));
    onClose();
  }, [add, t, onClose]);

  /**
   * Creates the patient from the window (R9). Returns the messages of its form: under a field,
   * or `submit` for the form itself (TODO-026); none on success.
   */
  const createPatient = useCallback(
    async (data: { name: string; ssn?: string }): Promise<Record<string, FormMessage>> => {
      const result = await gateway.createNewPatient(data.name, data.ssn ?? null);
      if (!result.success) {
        logger.error(`${TAG} Error creating patient`, { code: result.error.code });
        return newPatientMessages(result.error, patients);
      }
      choosePatient(result.data);
      setNewPatient(NO_NEW_PATIENT);
      return {};
    },
    [patients, choosePatient],
  );

  const patientItems = usePatientItems(patients);
  const sortedFunds = useMemo(
    () => funds.toSorted((a, b) => a.fund_identifier.localeCompare(b.fund_identifier)),
    [funds],
  );
  const added = lastAdded && {
    id: lastAdded.id,
    patient: patients.find((p) => p.id === lastAdded.patient_id)?.name ?? "—",
    type: procedureTypes.find((type) => type.id === lastAdded.procedure_type_id)?.name ?? "—",
    date: lastAdded.procedure_date,
    amount: lastAdded.billed_amount,
  };

  return {
    patientItems,
    sortedFunds,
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
    addAndContinue,
    addAndClose,
    newPatient,
    openNewPatient: (query: string) => setNewPatient({ open: true, query }),
    closeNewPatient: () => setNewPatient(NO_NEW_PATIENT),
    createPatient,
  };
}
