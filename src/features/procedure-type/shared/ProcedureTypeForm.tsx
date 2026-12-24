import { useTranslation } from "react-i18next";
import { AmountField, TextField } from "@/ui/components";
import type { FormErrors, ProcedureTypeFormData } from "./types";

interface ProcedureTypeFormProps {
  formData: ProcedureTypeFormData;
  errors?: FormErrors;
  handleChange: (e: React.ChangeEvent<HTMLInputElement>) => void;
  handleAmountChange: (amount: number | null) => void;
  idPrefix?: string;
}

export function ProcedureTypeForm({
  formData,
  errors,
  handleChange,
  handleAmountChange,
  idPrefix = "procedure-type",
}: ProcedureTypeFormProps) {
  const { t } = useTranslation("procedure-type");

  return (
    <div className="space-y-6">
      <TextField
        id={`${idPrefix}-name`}
        label={t("form.name")}
        type="text"
        value={formData.name}
        onChange={handleChange}
        name="name"
        placeholder={t("form.name_placeholder")}
        error={errors?.name}
        required
      />
      <AmountField
        id={`${idPrefix}-defaultAmount`}
        label={t("form.amount")}
        value={formData.defaultAmount}
        onChange={handleAmountChange}
        error={errors?.defaultAmount}
        required
      />
      <TextField
        id={`${idPrefix}-category`}
        label={t("form.category")}
        type="text"
        value={formData.category}
        onChange={handleChange}
        name="category"
        placeholder={t("form.category_placeholder")}
      />
    </div>
  );
}
