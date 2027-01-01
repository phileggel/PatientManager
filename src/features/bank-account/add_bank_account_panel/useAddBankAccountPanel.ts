import { type FormEvent, useState } from "react";
import { useTranslation } from "react-i18next";
import { logger } from "@/infra/logger";
import { toastService } from "@/ui/components/snackbar";
import { soundService } from "@/ui/sound/soundService";
import { createBankAccount } from "../gateway";
import { bankAccountFieldErrorKeys, formatBankError } from "../shared/presenter";
import type { BankAccountFormData, FormErrors } from "../shared/types";

interface UseAddBankAccountPanelReturn {
  formData: BankAccountFormData;
  errors: FormErrors;
  loading: boolean;
  handleChange: (e: React.ChangeEvent<HTMLInputElement>) => void;
  handleSubmit: (e: FormEvent<HTMLFormElement>) => Promise<void>;
}

export function useAddBankAccountPanel(): UseAddBankAccountPanelReturn {
  const { t } = useTranslation("bank");
  const [formData, setFormData] = useState<BankAccountFormData>({
    name: "",
    iban: "",
  });
  const [errors, setErrors] = useState<FormErrors>({});
  const [loading, setLoading] = useState(false);

  const handleChange = (e: React.ChangeEvent<HTMLInputElement>) => {
    const { name, value } = e.target;
    setFormData((prev) => ({
      ...prev,
      [name]: value,
    }));
    // Clear error for this field when user starts typing
    if (errors[name as keyof FormErrors]) {
      setErrors((prev) => ({
        ...prev,
        [name]: undefined,
      }));
    }
  };

  const validate = (): boolean => {
    const newErrors: FormErrors = {};

    if (!formData.name.trim()) {
      soundService.play("refused");
      newErrors.name = t("account.add.name_required");
    }

    setErrors(newErrors);
    return Object.keys(newErrors).length === 0;
  };

  const handleSubmit = async (e: FormEvent<HTMLFormElement>) => {
    e.preventDefault();

    if (!validate()) {
      return;
    }

    setLoading(true);

    try {
      const iban = formData.iban.trim() || null;
      const result = await createBankAccount(formData.name.trim(), iban);

      if (result.success) {
        logger.info("Bank account created", { name: formData.name });
        setFormData({ name: "", iban: "" });
        toastService.show("success", t("account.add.success"));
        // Backend event will trigger useCacheSync to refresh data
      } else {
        logger.error("Failed to create bank account", { code: result.error.code });
        const fields = bankAccountFieldErrorKeys(result.error);
        if (fields) {
          soundService.play("refused");
          setErrors({ name: fields.name && t(fields.name), iban: fields.iban && t(fields.iban) });
          return;
        }
        const { key, params } = formatBankError(result.error);
        toastService.show("error", t(key, params));
      }
    } catch (err) {
      logger.error("Exception creating bank account", { error: err });
      toastService.show("error", t("account.add.error_unknown"));
    } finally {
      setLoading(false);
    }
  };

  return {
    formData,
    errors,
    loading,
    handleChange,
    handleSubmit,
  };
}
