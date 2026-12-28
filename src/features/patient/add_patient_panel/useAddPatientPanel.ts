import { type FormEvent, useState } from "react";
import { flushSync } from "react-dom";
import { useTranslation } from "react-i18next";
import { addPatient } from "@/features/patient/gateway";
import { useCacheStore } from "@/infra/cache/store";
import { logger } from "@/infra/logger";
import { useRecordedPatientsStore } from "@/infra/patient/recordedPatientsStore";
import { toastService } from "@/ui/components/snackbar";
import { soundService } from "@/ui/sound/soundService";
import {
  formatPatientCreationError,
  isNameMissing,
  ssnAlreadyUsedMessage,
} from "../shared/presenter";
import type { FormErrors, PatientFormData } from "../shared/types";

export function useAddPatientPanel() {
  const { t } = useTranslation("patient");
  const { t: tc } = useTranslation("common");
  const patients = useCacheStore((state) => state.patients);

  const [formData, setFormData] = useState<PatientFormData>({
    name: "",
    ssn: "",
  });
  const [errors, setErrors] = useState<FormErrors>({});
  const [loading, setLoading] = useState(false);
  const askAboutRecorded = useRecordedPatientsStore((state) => state.ask);
  /** The recorded patient the user looks at instead of creating one (PAT-S9). */
  const [viewedId, setViewedId] = useState<string | null>(null);

  const handleChange = (e: React.ChangeEvent<HTMLInputElement>) => {
    const { name, value } = e.target;
    setFormData((prev) => ({
      ...prev,
      [name]: value,
    }));
    // Clear error for this field as user types
    if (errors[name as keyof FormErrors]) {
      setErrors((prev) => ({
        ...prev,
        [name]: undefined,
      }));
    }
  };

  const handleSubmit = async (e: FormEvent) => {
    e.preventDefault();

    logger.debug("Submitting add patient form", { hasSsn: !!formData.ssn.trim() });
    setLoading(true);

    try {
      let result = await addPatient(formData.name, formData.ssn, false);
      if (!result.success && result.error.code === "PatientMaybeRecorded") {
        const answer = await askAboutRecorded({
          name: formData.name,
          patients: result.error.patients,
          use: "view",
        });
        if (answer.kind === "back") {
          // The fields are disabled while the creation runs: usable before one takes the focus.
          flushSync(() => setLoading(false));
          document.getElementById("add-patient-name")?.focus();
          return;
        }
        if (answer.kind === "use") {
          setViewedId(answer.patientId);
          return;
        }
        result = await addPatient(formData.name, formData.ssn, true);
      }
      const ssnMessage = result.success ? null : ssnAlreadyUsedMessage(result.error, patients);

      if (result.success) {
        logger.info("Patient added successfully");
        setFormData({ name: "", ssn: "" });
        setErrors({});
        toastService.show("success", t("action.add_success", { name: result.data?.name }));
      } else if (isNameMissing(result.error)) {
        soundService.play("refused");
        setErrors({ name: t("form.name_required") });
      } else if (ssnMessage) {
        soundService.play("refused");
        setErrors({ ssn: t(ssnMessage.key, ssnMessage.params) });
      } else {
        const { key, params } = formatPatientCreationError(result.error);
        logger.error("Failed to add patient", { code: result.error.code });
        toastService.show("error", t("action.add_error", { error: t(key, params) }));
      }
    } catch (error) {
      logger.error("Exception occurred while adding patient", { error });
      toastService.show("error", tc("error.unknown"));
    } finally {
      setLoading(false);
    }
  };

  return {
    formData,
    errors,
    loading,
    viewed: patients.find((patient) => patient.id === viewedId) ?? null,
    closeViewed: () => setViewedId(null),
    handleChange,
    handleSubmit,
  };
}
