import { UserPen } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { Patient } from "@/bindings";
import { useEditedPatientStore } from "@/infra/patient/editedPatientStore";
import { Button, ComboboxField, TextField } from "@/ui/components";
import type { usePatientItems } from "../../hooks/usePatientItems";
import { formatPatientLabel } from "../../model";

interface ProcedurePatientFieldProps {
  isReadOnly: boolean;
  items: ReturnType<typeof usePatientItems>;
  patient: Patient | undefined;
  patientId: string;
  onChange: (id: string) => void;
  error: string | undefined;
}

/** The patient of a procedure (R28, R29, R32), and the way to its own window (PRC-016). */
export function ProcedurePatientField({
  isReadOnly,
  items,
  patient,
  patientId,
  onChange,
  error,
}: ProcedurePatientFieldProps) {
  const { t } = useTranslation("procedure");
  const { t: tc } = useTranslation("common");
  const editPatient = useEditedPatientStore((state) => state.open);

  return (
    <div className="flex items-start gap-2">
      <div className="min-w-0 flex-1">
        {isReadOnly ? (
          <TextField
            id="procedure-form-view-patient"
            label={t("form.patient")}
            value={patient ? formatPatientLabel(patient) : "—"}
            readOnly
          />
        ) : (
          <ComboboxField
            id="procedure-form-update-patient"
            label={t("form.patient")}
            items={items}
            displayKey="label"
            idKey="id"
            searchKeys={["name", "label"]}
            priorityKey="hasSsn"
            value={patientId}
            onChange={onChange}
            placeholder={t("form.select_patient")}
            noResultLabel={(query) => t("form.no_patient_found", { query })}
            error={error}
          />
        )}
      </div>
      <Button
        id="procedure-form-edit-patient"
        variant="outline"
        size="lg"
        icon={<UserPen size={16} />}
        aria-label={t("action.edit_patient")}
        className="mt-6 px-6 text-sm"
        disabled={!patient}
        onClick={() => patient && editPatient(patient.id)}
      >
        {tc("action.edit")}
      </Button>
    </div>
  );
}
