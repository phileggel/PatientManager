/**
 * useProcedureFormModal — unified hook for create, edit and view procedure modal.
 *
 * Create mode: auto-fill from patient history (R4), patient inline creation (R9),
 *              calls addProcedure on submit.
 * Edit mode:   initialises from existing Procedure, ComboboxField for patient (R29),
 *              calls updateProcedure (payment fields passed through unchanged).
 * View mode:   procedure_type_id editable only (R26), calls updateProcedure with
 *              all other fields preserved from the original procedure.
 */

import { useCallback, useEffect, useMemo, useState } from "react";
import type { Patient, Procedure } from "@/bindings";
import { formatPatientError, ssnAlreadyUsedMessage } from "@/features/patient/shared/presenter";
import { useCacheStore } from "@/infra/cache/store";
import { logger } from "@/infra/logger";
import { toEuros } from "@/ui/format/amount";
import { todayIsoDate } from "@/ui/format/formatters";
import * as gateway from "../../api/gateway";
import type { FormMessage } from "../../hooks/useCreateEntityForm";
import { formatPatientLabel } from "../../model";
import { patientNameErrorKey } from "../../shared/presenter";
import { useProcedureFormSubmit } from "./useProcedureFormSubmit";

const TAG = "[useProcedureFormModal]";

interface UseProcedureFormModalOptions {
  mode: "create" | "edit" | "view";
  procedure?: Procedure | null;
  isOpen?: boolean;
  onSuccess?: () => void;
  onClose: () => void;
}

/** The fields filled from the patient, not by the user: another patient replaces them (#1158). */
const NOTHING_PREFILLED = { fund: false, type: false, amount: false };

export function useProcedureFormModal({
  mode,
  procedure,
  isOpen = true,
  onSuccess,
  onClose,
}: UseProcedureFormModalOptions) {
  const patients = useCacheStore((state) => state.patients);
  const funds = useCacheStore((state) => state.funds);
  const procedureTypes = useCacheStore((state) => state.procedureTypes);

  // Form state
  const [patientId, setPatientId] = useState(procedure?.patient_id ?? "");
  const [fundId, setFundId] = useState(procedure?.fund_id ?? "");
  const [procedureTypeId, setProcedureTypeId] = useState(procedure?.procedure_type_id ?? "");
  const [procedureDate, setProcedureDate] = useState(procedure?.procedure_date ?? "");
  const [billedAmount, setBilledAmount] = useState(toEuros(procedure?.billed_amount ?? null));

  // NUM-012 — a text that is no amount is not an empty field: nothing is filled in over it.
  const [isAmountUnread, setIsAmountUnread] = useState(false);
  // A closed window loses the typed text, and its field reopens empty.
  useEffect(() => {
    if (!isOpen) setIsAmountUnread(false);
  }, [isOpen]);

  const [prefilled, setPrefilled] = useState(NOTHING_PREFILLED);

  // Creation modal state (create mode only)
  const [patientModal, setPatientModal] = useState({ open: false, query: "" });

  const reset = useCallback(() => {
    setPatientId("");
    setFundId("");
    setProcedureTypeId("");
    setProcedureDate("");
    setBilledAmount(null);
    setIsAmountUnread(false);
    setPrefilled(NOTHING_PREFILLED);
  }, []);

  const { loading, fieldErrors, setFieldErrors, clearFieldError, handleSubmit } =
    useProcedureFormSubmit({
      mode,
      procedure,
      values: { patientId, fundId, procedureTypeId, procedureDate, billedAmount },
      reset,
      onSuccess,
      onClose,
    });

  // A cancelled creation leaves nothing for the next one (#1158).
  useEffect(() => {
    if (isOpen || mode !== "create") return;
    reset();
    setFieldErrors({});
  }, [isOpen, mode, reset, setFieldErrors]);

  // Extract primitives to use as stable effect deps (avoids object identity issues)
  const initPatientId = procedure?.patient_id ?? "";
  const initFundId = procedure?.fund_id ?? "";
  const initProcedureTypeId = procedure?.procedure_type_id ?? "";
  const initProcedureDate = procedure?.procedure_date ?? "";
  const initBilledAmount = procedure?.billed_amount ?? null;

  // Reset form when procedure changes (edit/view modal re-opened with different row)
  useEffect(() => {
    setPatientId(initPatientId);
    setFundId(initFundId);
    setProcedureTypeId(initProcedureTypeId);
    setProcedureDate(initProcedureDate);
    setBilledAmount(toEuros(initBilledAmount));
    setIsAmountUnread(false);
    setFieldErrors({});
  }, [
    initPatientId,
    initFundId,
    initProcedureTypeId,
    initProcedureDate,
    initBilledAmount,
    setFieldErrors,
  ]);

  const changeProcedureDate = useCallback(
    (date: string) => {
      setProcedureDate(date);
      clearFieldError("procedureDate");
    },
    [clearFieldError],
  );

  const changeFund = useCallback((id: string) => {
    setFundId(id);
    setPrefilled((prev) => ({ ...prev, fund: false }));
  }, []);

  const changeBilledAmount = useCallback(
    (amount: number | null, isUnread = false) => {
      setBilledAmount(amount);
      setIsAmountUnread(isUnread);
      setPrefilled((prev) => ({ ...prev, amount: false }));
      clearFieldError("billedAmount");
    },
    [clearFieldError],
  );

  const isAmountEmpty = billedAmount == null && !isAmountUnread;

  // Auto-fill from the patient (create mode only): a field still empty, or filled from the
  // patient chosen before, takes this one's value; what the user entered stays.
  const fillFrom = useCallback(
    (patient: Patient) => {
      const type = procedureTypes.find((pt) => pt.id === patient.latest_procedure_type);
      const fills = {
        fund: !fundId || prefilled.fund,
        type: !procedureTypeId || prefilled.type,
        amount: isAmountEmpty || prefilled.amount,
      };
      if (fills.fund) setFundId(patient.latest_fund ?? "");
      if (fills.type) setProcedureTypeId(type?.id ?? "");
      // #606 — a pre-filled type answers « Choose a procedure type. ».
      if (fills.type && type) clearFieldError("procedureTypeId");
      if (fills.amount) setBilledAmount(toEuros(patient.latest_procedure_amount));
      if (fills.amount && patient.latest_procedure_amount != null) clearFieldError("billedAmount");
      if (!procedureDate) changeProcedureDate(todayIsoDate());
      setPrefilled(fills);
    },
    [
      procedureTypes,
      fundId,
      procedureTypeId,
      procedureDate,
      isAmountEmpty,
      prefilled,
      clearFieldError,
      changeProcedureDate,
    ],
  );

  const handlePatientChange = useCallback(
    (id: string) => {
      setPatientId(id);
      clearFieldError("patientId");
      const patient = patients.find((p) => p.id === id);
      if (patient && mode === "create") fillFrom(patient);
    },
    [patients, mode, clearFieldError, fillFrom],
  );

  // Auto-fill amount on procedure type selection (create mode only).
  // Amount is propagated only when it is still in its not-initialized state.
  const handleProcedureTypeChange = useCallback(
    (id: string) => {
      setProcedureTypeId(id);
      setPrefilled((prev) => ({ ...prev, type: false }));
      clearFieldError("procedureTypeId");
      if (!id || mode !== "create") return;
      if (!isAmountEmpty) return;
      const procedureType = procedureTypes.find((pt) => pt.id === id);
      if (procedureType) changeBilledAmount(toEuros(procedureType.default_amount));
    },
    [procedureTypes, isAmountEmpty, mode, clearFieldError, changeBilledAmount],
  );

  // Patient inline creation handler (create mode only, R9)
  // Returns the new-patient form's messages: under a field, or `submit` for the form (TODO-026); none on success.
  const handlePatientCreated = useCallback(
    async (data: { name: string; ssn?: string }): Promise<Record<string, FormMessage>> => {
      const result = await gateway.createNewPatient(data.name, data.ssn ?? null);
      if (!result.success) {
        logger.error(`${TAG} Error creating patient`, { code: result.error.code });
        const nameKey = patientNameErrorKey(result.error);
        if (nameKey) return { name: { key: nameKey } };
        const ssnMessage = ssnAlreadyUsedMessage(result.error, patients);
        if (ssnMessage) return { ssn: ssnMessage };
        // A refusal that names no field keeps the form open, its reason shown in it (F30).
        return { submit: formatPatientError(result.error) };
      }
      const patient: Patient = result.data;
      setPatientId(patient.id);
      clearFieldError("patientId");
      // #606 — a patient created here gets today's date like a chosen one.
      if (mode === "create") fillFrom(patient);
      setPatientModal({ open: false, query: "" });
      return {};
    },
    [clearFieldError, mode, fillFrom, patients],
  );

  const selectedPatient = useMemo(
    () => patients.find((p) => p.id === patientId),
    [patients, patientId],
  );
  const sortedFunds = useMemo(
    () => funds.toSorted((a, b) => a.fund_identifier.localeCompare(b.fund_identifier)),
    [funds],
  );

  // Patient items formatted with INS for ComboboxField (R28, R31).
  // `hasSsn` flag opts the combobox into surfacing SSN-bearing patients first
  // (matches the priorityKey contract on ComboboxField); `name` is searched on its own, so
  // that a whole name typed is an exact match whatever the label adds to it (#1169).
  const patientItems = useMemo(
    () =>
      patients.map((p) => ({
        id: p.id,
        name: p.name ?? "",
        label: formatPatientLabel(p),
        hasSsn: !!p.ssn,
      })),
    [patients],
  );

  return {
    // Reference data
    patientItems,
    sortedFunds,
    procedureTypes,
    // Derived
    selectedPatient,
    // Form state
    patientId,
    handlePatientChange,
    fundId,
    setFundId: changeFund,
    procedureTypeId,
    handleProcedureTypeChange,
    procedureDate,
    setProcedureDate: changeProcedureDate,
    billedAmount,
    setBilledAmount: changeBilledAmount,
    loading,
    fieldErrors,
    handleSubmit,
    // Creation modals (create mode only)
    patientModal,
    setPatientModal,
    handlePatientCreated,
  };
}
