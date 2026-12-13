import { useTranslation } from "react-i18next";
import { useCacheStore } from "@/infra/cache/store";
import { Button } from "@/ui/components";

interface RefundButtonProps {
  disabled: boolean;
  onClick: () => void;
}

/** The refund of a procedure a fund has paid; with no bank account it says why it is off (REF-070). */
export function RefundButton({ disabled, onClick }: RefundButtonProps) {
  const { t } = useTranslation("overpayment");
  const hasNoAccount = useCacheStore((state) => state.bankAccounts.length === 0);

  return (
    <span title={hasNoAccount ? t("no_account_tooltip") : undefined} className="flex-1">
      <Button
        id="procedure-form-modal-refund"
        type="button"
        onClick={onClick}
        variant="primary"
        disabled={hasNoAccount || disabled}
        className="w-full"
      >
        {t("action.refund")}
      </Button>
    </span>
  );
}
