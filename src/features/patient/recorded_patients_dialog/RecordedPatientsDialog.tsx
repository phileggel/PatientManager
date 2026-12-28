import { useTranslation } from "react-i18next";
import type { PatientSummary } from "@/bindings";
import { Button, Dialog, RecordList } from "@/ui/components";
import { useFormatters } from "@/ui/format/formatters";
import { BACK_ID, useRecordedPatientsDialog } from "./useRecordedPatientsDialog";

/**
 * PAT-021, PAT-025 — asks before a patient is created whose name is recorded already, or close
 * to one that is. The application mounts it once, for each screen that creates a patient.
 */
export function RecordedPatientsDialog() {
  const { t } = useTranslation("patient");
  const { formatDate } = useFormatters();
  const { question, answer } = useRecordedPatientsDialog();

  if (!question) return null;

  const activity = ({ procedure_count, latest_procedure_date }: PatientSummary) =>
    latest_procedure_date
      ? t("duplicates.activity", {
          count: procedure_count,
          date: formatDate(latest_procedure_date),
        })
      : t("duplicates.no_procedure");
  const goBack = () => answer({ kind: "back" });

  return (
    <Dialog
      id="recorded-patients-dialog"
      isOpen
      onClose={goBack}
      title={t("recorded.title")}
      maxWidth="max-w-lg"
      actions={
        <>
          <Button id={BACK_ID} variant="secondary" onClick={goBack}>
            {t("recorded.back")}
          </Button>
          <Button
            id="recorded-patients-create"
            variant="outline"
            onClick={() => answer({ kind: "create" })}
          >
            {t("recorded.create")}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-4">
        <p className="text-sm text-m3-on-surface-variant leading-relaxed">
          {t("recorded.intro", { count: question.patients.length, name: question.name.trim() })}
        </p>
        <RecordList
          idPrefix="recorded-patients"
          records={question.patients.map((patient) => ({
            id: patient.id,
            name: patient.name,
            lines: [`${t("list.ssn")} ${patient.ssn || "—"}`, activity(patient)],
            action: (
              <Button
                id={`recorded-patients-use-${patient.id}`}
                size="sm"
                variant="primary"
                onClick={() => answer({ kind: "use", patientId: patient.id })}
              >
                {t(`recorded.${question.use}`)}
              </Button>
            ),
          }))}
        />
      </div>
    </Dialog>
  );
}
