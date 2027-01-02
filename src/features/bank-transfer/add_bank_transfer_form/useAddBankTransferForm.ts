import { useState } from "react";
import { useTranslation } from "react-i18next";
import type { BankAccount, BankManualMatchError, BankManualMatchResult } from "@/bindings";
import { useCacheStore } from "@/infra/cache/store";
import { logger } from "@/infra/logger";
import type { ServiceResult } from "@/types/api";
import { toastService } from "@/ui/components/snackbar";
import { soundService } from "@/ui/sound/soundService";
import { createFundTransfer, createFundWireFromProcedures } from "../gateway";
import {
  type BankEntryFieldErrorKeys,
  bankEntryFieldErrorKeys,
  formatBankManualMatchError,
} from "../shared/errorPresenter";
import type { FundWireScope } from "../shared/presenter";
import { useSelectionTotal } from "../shared/useSelectionTotal";

/**
 * The add window of the fund wires (#642). A saved wire resets the form and calls `onSaved`
 * (the window closes).
 */
export function useAddBankTransferForm(onSaved?: () => void) {
  const { t } = useTranslation("bank");

  const bankAccounts = useCacheStore((state) => state.bankAccounts);
  const funds = useCacheStore((state) => state.funds);

  const [transferDate, setTransferDateState] = useState<string>("");
  const [bankAccount, setBankAccountState] = useState<string>("");
  // #712 — a fund wire settles groups, or the open procedures of one fund (BSM-056).
  const [scope, setScope] = useState<FundWireScope>("groups");
  const [fundId, setFundIdState] = useState<string>("");
  const [selectedGroupIds, setSelectedGroupIds] = useState<string[]>([]);
  const [selectedProcedureIds, setSelectedProcedureIds] = useState<string[]>([]);
  const [submitting, setSubmitting] = useState(false);
  // BSM-023 — the message key under each refused field; the component translates.
  const [fieldErrors, setFieldErrors] = useState<BankEntryFieldErrorKeys>({});

  const onOpenProcedures = scope === "procedures";
  // BSM-072 — the amount the selection gives, as the backend totals it.
  const totalAmountMillis = useSelectionTotal(
    onOpenProcedures ? "procedures" : "groups",
    onOpenProcedures ? selectedProcedureIds : selectedGroupIds,
  );

  const fundOptions = funds.map((fund) => ({ value: fund.id, label: fund.name }));

  // BAC-050A — the store holds the user's accounts only.
  const bankAccountOptions = bankAccounts.map((acc: BankAccount) => ({
    value: acc.id,
    label: acc.name,
  }));

  const setTransferDate = (value: string) => {
    setTransferDateState(value);
    // The date's window offers other items; open procedures have no date bound (BSM-050).
    if (!onOpenProcedures) setSelectedGroupIds([]);
    setFieldErrors((prev) => ({ ...prev, transferDate: undefined }));
  };

  const setBankAccount = (value: string) => {
    setBankAccountState(value);
    setFieldErrors((prev) => ({ ...prev, bankAccount: undefined }));
  };

  // #712 — switching side empties the selection, as « Rapprocher » does: never both.
  const handleScopeChange = (next: FundWireScope) => {
    if (next === scope) return;
    setScope(next);
    setSelectedGroupIds([]);
    setSelectedProcedureIds([]);
  };

  // #712 — another fund has other open procedures.
  const setFundId = (value: string) => {
    setFundIdState(value);
    setSelectedProcedureIds([]);
  };

  const handleFundGroupSelectionChange = setSelectedGroupIds;
  const handleProcedureSelectionChange = setSelectedProcedureIds;

  const resetForm = () => {
    setTransferDateState("");
    setBankAccountState("");
    setScope("groups");
    setFundIdState("");
    setSelectedGroupIds([]);
    setSelectedProcedureIds([]);
    setFieldErrors({});
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();

    // The form sends what it holds; the backend judges it (BSM-020).
    setFieldErrors({});

    setSubmitting(true);
    try {
      let result: ServiceResult<BankManualMatchResult, BankManualMatchError>;

      if (onOpenProcedures) {
        result = await createFundWireFromProcedures(
          bankAccount,
          transferDate,
          fundId,
          selectedProcedureIds,
        );
      } else {
        result = await createFundTransfer(bankAccount, transferDate, selectedGroupIds);
      }

      if (result.success) {
        toastService.show("success", t("transfer.fund.added"));
        resetForm();
        onSaved?.();
      } else {
        const fields = bankEntryFieldErrorKeys(result.error, "fund");
        if (fields) {
          setFieldErrors(fields);
          soundService.play("refused");
          return;
        }
        const { key, params } = formatBankManualMatchError(result.error);
        toastService.show("error", t(key, params));
      }
    } catch (error) {
      logger.error("[useAddBankTransferForm] Exception", { error });
      toastService.show("error", t("transfer.error_unknown"));
    } finally {
      setSubmitting(false);
    }
  };

  // #642 — something entered: closing asks first.
  const isDirty =
    transferDate !== "" ||
    bankAccount !== "" ||
    scope !== "groups" ||
    fundId !== "" ||
    selectedGroupIds.length > 0 ||
    selectedProcedureIds.length > 0;

  return {
    transferDate,
    setTransferDate,
    bankAccount,
    setBankAccount,
    scope,
    handleScopeChange,
    fundId,
    setFundId,
    fundOptions,
    selectedGroupIds,
    selectedProcedureIds,
    totalAmountMillis,
    handleFundGroupSelectionChange,
    handleProcedureSelectionChange,
    submitting,
    fieldErrors,
    bankAccountOptions,
    isDirty,
    resetForm,
    handleSubmit,
  };
}
