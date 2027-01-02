/**
 * useProcedureFormModal — the window that edits or views a procedure.
 *
 * Edit mode: every field starts from the procedure (R29).
 * View mode: procedure_type_id editable only (R26), the other fields as they are.
 *
 * A procedure is added by another window (`add_procedure_modal/`).
 */

import { useCallback, useEffect, useMemo, useState } from "react";
import type { ExpectedPaymentMethod, Procedure } from "@/bindings";
import { useCacheStore } from "@/infra/cache/store";
import { toEuros } from "@/ui/format/amount";
import { usePatientItems } from "../../hooks/usePatientItems";
import { useProcedureFormSubmit } from "./useProcedureFormSubmit";

interface UseProcedureFormModalOptions {
  mode: "edit" | "view";
  procedure?: Procedure | null;
  /** It is then read as paid in cash, whatever was expected (PRO-363). */
  isPaidByOwnCash?: boolean;
  onSuccess?: () => void;
  onClose: () => void;
}

export function useProcedureFormModal({
  mode,
  procedure,
  isPaidByOwnCash = false,
  onSuccess,
  onClose,
}: UseProcedureFormModalOptions) {
  const patients = useCacheStore((state) => state.patients);
  const funds = useCacheStore((state) => state.funds);
  const procedureTypes = useCacheStore((state) => state.procedureTypes);

  const initExpectedPaymentMethod = isPaidByOwnCash
    ? "CASH"
    : (procedure?.expected_payment_method ?? "FUND");

  // Form state
  const [patientId, setPatientId] = useState(procedure?.patient_id ?? "");
  const [fundId, setFundId] = useState(procedure?.fund_id ?? "");
  const [procedureTypeId, setProcedureTypeId] = useState(procedure?.procedure_type_id ?? "");
  const [procedureDate, setProcedureDate] = useState(procedure?.procedure_date ?? "");
  const [billedAmount, setBilledAmount] = useState(toEuros(procedure?.billed_amount ?? null));

  const [expectedPaymentMethod, setExpectedPaymentMethod] =
    useState<ExpectedPaymentMethod>(initExpectedPaymentMethod);

  const { loading, fieldErrors, setFieldErrors, clearFieldError, handleSubmit } =
    useProcedureFormSubmit({
      mode,
      procedure,
      values: {
        patientId,
        fundId,
        procedureTypeId,
        procedureDate,
        billedAmount,
        expectedPaymentMethod,
      },
      onSuccess,
      onClose,
    });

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
    setExpectedPaymentMethod(initExpectedPaymentMethod);
    setFieldErrors({});
  }, [
    initPatientId,
    initFundId,
    initProcedureTypeId,
    initProcedureDate,
    initBilledAmount,
    initExpectedPaymentMethod,
    setFieldErrors,
  ]);

  const changePatient = useCallback(
    (id: string) => {
      setPatientId(id);
      clearFieldError("patientId");
    },
    [clearFieldError],
  );

  const changeProcedureType = useCallback(
    (id: string) => {
      setProcedureTypeId(id);
      clearFieldError("procedureTypeId");
    },
    [clearFieldError],
  );

  const changeProcedureDate = useCallback(
    (date: string) => {
      setProcedureDate(date);
      clearFieldError("procedureDate");
    },
    [clearFieldError],
  );

  const changeBilledAmount = useCallback(
    (amount: number | null) => {
      setBilledAmount(amount);
      clearFieldError("billedAmount");
    },
    [clearFieldError],
  );

  const selectedPatient = useMemo(
    () => patients.find((p) => p.id === patientId),
    [patients, patientId],
  );
  const sortedFunds = useMemo(
    () => funds.toSorted((a, b) => a.fund_identifier.localeCompare(b.fund_identifier)),
    [funds],
  );
  const patientItems = usePatientItems(patients);

  return {
    // Reference data
    patientItems,
    sortedFunds,
    procedureTypes,
    // Derived
    selectedPatient,
    // Form state
    patientId,
    handlePatientChange: changePatient,
    fundId,
    setFundId,
    procedureTypeId,
    handleProcedureTypeChange: changeProcedureType,
    procedureDate,
    setProcedureDate: changeProcedureDate,
    billedAmount,
    setBilledAmount: changeBilledAmount,
    expectedPaymentMethod,
    setExpectedPaymentMethod,
    loading,
    fieldErrors,
    handleSubmit,
  };
}
