import { UserPlus } from "lucide-react";
import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { PatientForm } from "@/features/patient/shared/PatientForm";
import { logger } from "@/infra/logger";
import { Button } from "@/ui/components";
import { EditPatientModal } from "../edit_patient_modal/EditPatientModal";
import { useAddPatientPanel } from "./useAddPatientPanel";

export function AddPatientPanel() {
  const { t } = useTranslation("patient");

  useEffect(() => {
    logger.info("[AddPatientPanel] Component mounted");
  }, []);

  const { formData, errors, loading, viewed, closeViewed, handleChange, handleSubmit } =
    useAddPatientPanel();

  return (
    <>
      <form id="add-patient-form" onSubmit={handleSubmit} className="flex flex-col gap-6">
        <fieldset disabled={loading} className="disabled:opacity-50">
          <PatientForm
            formData={formData}
            errors={errors}
            handleChange={handleChange}
            idPrefix="add-patient"
          />
        </fieldset>
        <Button
          id="add-patient-submit"
          type="submit"
          form="add-patient-form"
          variant="primary"
          loading={loading}
          icon={<UserPlus size={18} />}
        >
          {loading ? t("action.adding") : t("action.add")}
        </Button>
      </form>
      <EditPatientModal isOpen={!!viewed} onClose={closeViewed} patient={viewed} />
    </>
  );
}
