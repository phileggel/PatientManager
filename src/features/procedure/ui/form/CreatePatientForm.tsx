import { useEffect } from "react";
import { useTranslation } from "react-i18next";

import {
  type FormMessage,
  useCreateEntityForm,
} from "@/features/procedure/hooks/useCreateEntityForm";
import { logger } from "@/infra/logger";
import { Button, Dialog, ErrorNotice, TextField } from "@/ui/components";

export interface CreatePatientFormData {
  name: string;
  ssn?: string;
}

interface CreatePatientFormProps {
  isOpen: boolean;
  onClose: () => void;
  /** Returns the messages to show under the refused fields, none on success, null to go on. */
  onSubmit: (data: CreatePatientFormData) => Promise<Record<string, FormMessage> | null>;
  initialQuery?: string;
}

/**
 * Form fields for patient creation
 */
type PatientFields = {
  name: string;
  ssn: string;
};

/**
 * CreatePatientForm - Presentational component for creating patients
 *
 * Business logic is handled by useCreateEntityForm hook.
 * This component focuses solely on rendering UI.
 */
export function CreatePatientForm({
  isOpen,
  onClose,
  onSubmit,
  initialQuery,
}: CreatePatientFormProps) {
  const { t } = useTranslation("procedure");
  const { t: tc } = useTranslation("common");

  useEffect(() => {
    logger.info("[CreatePatientForm] Component mounted");
  }, []);

  const form = useCreateEntityForm<PatientFields, CreatePatientFormData>({
    entityName: "patient",
    initialFields: {
      name: "",
      ssn: "",
    },
    initialQuery,
    queryField: "name",
    toFormData: (fields) => ({
      name: fields.name.trim(),
      ssn: fields.ssn.trim() || undefined,
    }),
    onSubmit,
    firstFieldId: "patient-name",
    onClose,
  });

  const message = (field: string) => {
    const error = form.errors[field];
    return error && t(error.key, error.params);
  };

  const actions = (
    <>
      <Button
        id="procedure-create-patient-cancel"
        type="button"
        variant="secondary"
        onClick={form.handleClose}
        disabled={form.isSubmitting}
      >
        {tc("action.cancel")}
      </Button>
      <Button
        id="procedure-create-patient-submit"
        type="submit"
        form="create-patient-form"
        variant="primary"
        loading={form.isSubmitting}
      >
        {t("create_patient.submit")}
      </Button>
    </>
  );

  return (
    <Dialog
      id="procedure-create-patient-dialog"
      isOpen={isOpen}
      onClose={form.handleClose}
      title={t("create_patient.title")}
      actions={actions}
    >
      <form id="create-patient-form" onSubmit={form.handleSubmit} className="flex flex-col gap-4">
        <TextField
          id="patient-name"
          label={t("create_patient.name_label")}
          type="text"
          value={form.fields.name}
          onChange={(e) => form.updateField("name", e.target.value)}
          placeholder={t("create_patient.name_placeholder")}
          error={message("name")}
          disabled={form.isSubmitting}
          autoFocus
        />

        <TextField
          id="patient-ssn"
          label={t("create_patient.ssn_label")}
          type="text"
          value={form.fields.ssn}
          onChange={(e) => form.updateField("ssn", e.target.value)}
          placeholder={t("create_patient.ssn_placeholder")}
          error={message("ssn")}
          disabled={form.isSubmitting}
        />

        {form.errors.submit && (
          <ErrorNotice id="create-patient-error">{message("submit")}</ErrorNotice>
        )}
      </form>
    </Dialog>
  );
}
