import { useMemo } from "react";
import type { Patient } from "@/bindings";
import { formatPatientLabel } from "../model";

/**
 * The patients as the choices of a ComboboxField, with their INS (R28, R31).
 * `hasSsn` is its `priorityKey`: the patients with an SSN come first. `name` is searched on
 * its own, so that a whole name typed is an exact match whatever the label adds to it (#1169).
 */
export function usePatientItems(patients: Patient[]) {
  return useMemo(
    () =>
      patients.map((patient) => ({
        id: patient.id,
        name: patient.name ?? "",
        label: formatPatientLabel(patient),
        hasSsn: !!patient.ssn,
      })),
    [patients],
  );
}
