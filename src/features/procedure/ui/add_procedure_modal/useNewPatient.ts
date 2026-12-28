import { useCallback, useState } from "react";
import type { Patient } from "@/bindings";
import { useCacheStore } from "@/infra/cache/store";
import { logger } from "@/infra/logger";
import { useRecordedPatientsStore } from "@/infra/patient/recordedPatientsStore";
import * as gateway from "../../api/gateway";
import type { FormMessage } from "../../hooks/useCreateEntityForm";
import { newPatientMessages } from "../../shared/presenter";

const TAG = "[useNewPatient]";
const CLOSED = { open: false, query: "" };

/** The patient created from the window that adds a procedure (R9), then chosen there. */
export function useNewPatient(choosePatient: (patient: Patient) => void) {
  const patients = useCacheStore((state) => state.patients);
  const askAboutRecorded = useRecordedPatientsStore((state) => state.ask);
  const [form, setForm] = useState(CLOSED);

  /**
   * Returns the messages of the form: under a field, or `submit` for the form itself (TODO-026);
   * none on success, and null when the user goes back to it. A recorded patient the user
   * chooses instead counts as a success (PAT-021, PAT-026).
   */
  const create = useCallback(
    async (data: { name: string; ssn?: string }): Promise<Record<string, FormMessage> | null> => {
      const ssn = data.ssn ?? null;
      let result = await gateway.createNewPatient(data.name, ssn, false);
      if (!result.success && result.error.code === "PatientMaybeRecorded") {
        const answer = await askAboutRecorded({
          name: data.name,
          patients: result.error.patients,
          use: "choose",
        });
        if (answer.kind === "back") return null;
        result =
          answer.kind === "use"
            ? await gateway.chooseRecordedPatient(answer.patientId, ssn)
            : await gateway.createNewPatient(data.name, ssn, true);
      }
      if (!result.success) {
        logger.error(`${TAG} Error creating patient`, { code: result.error.code });
        return newPatientMessages(result.error, patients);
      }
      choosePatient(result.data);
      setForm(CLOSED);
      return {};
    },
    [patients, choosePatient, askAboutRecorded],
  );

  return {
    form,
    open: useCallback((query: string) => setForm({ open: true, query }), []),
    close: useCallback(() => setForm(CLOSED), []),
    create,
  };
}
