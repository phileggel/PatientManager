import { useMemo } from "react";
import { useCacheStore } from "@/infra/cache/store";
import { useEditedPatientStore } from "@/infra/patient/editedPatientStore";
import { EditPatientModal } from "./EditPatientModal";

/**
 * PRC-016 — the window that edits the patient another screen names, over that screen's own
 * window. The application mounts it once.
 */
export function EditedPatientDialog() {
  const patientId = useEditedPatientStore((state) => state.patientId);
  const close = useEditedPatientStore((state) => state.close);
  // The patient as it was on opening: one read again meanwhile would undo what is typed.
  const patient = useMemo(
    () =>
      patientId === null
        ? null
        : (useCacheStore.getState().patients.find(({ id }) => id === patientId) ?? null),
    [patientId],
  );

  return <EditPatientModal patient={patient} isOpen={patientId !== null} onClose={close} />;
}
