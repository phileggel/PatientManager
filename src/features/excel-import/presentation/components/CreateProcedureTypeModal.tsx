import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import type { ProcedureType } from "@/bindings";
import * as procedureTypeGateway from "@/features/procedure-type/gateway";
import { formatProcedureError, isAmountNegative } from "@/features/procedure-type/shared/presenter";
import { logger } from "@/infra/logger";
import { AmountField, Button, ErrorNotice, FormModal, TextField } from "@/ui/components";
import { toThousandths } from "@/ui/format/amount";
import { soundService } from "@/ui/sound/soundService";

interface CreateProcedureTypeModalProps {
  isOpen: boolean;
  defaultAmount: number;
  onClose: () => void;
  onSuccess: (newType: ProcedureType) => void;
}

/**
 * CreateProcedureTypeModal: Modal for creating a new procedure type
 *
 * Used during Excel import to allow users to create missing procedure types
 * on-the-fly when mapping procedure amounts.
 *
 * Uses FormModal pattern with 2 fields:
 * - Name (required)
 * - Default Amount (pre-filled)
 */
export function CreateProcedureTypeModal({
  isOpen,
  defaultAmount,
  onClose,
  onSuccess,
}: CreateProcedureTypeModalProps) {
  const { t } = useTranslation("excel-import");
  const { t: tc } = useTranslation("common");
  const [newTypeName, setNewTypeName] = useState("");

  const [newTypeDefaultAmount, setNewTypeDefaultAmount] = useState<number | null>(defaultAmount);
  const [amountError, setAmountError] = useState<string | null>(null);

  useEffect(() => {
    logger.info("[CreateProcedureTypeModal] Component mounted");
  }, []);

  // Sync amount field when the modal opens for a different row
  useEffect(() => {
    if (isOpen) {
      setNewTypeDefaultAmount(defaultAmount);
      setAmountError(null);
    }
  }, [isOpen, defaultAmount]);
  const [isCreatingType, setIsCreatingType] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const handleClose = () => {
    setNewTypeName("");
    setNewTypeDefaultAmount(defaultAmount);
    setAmountError(null);
    setError(null);
    onClose();
  };

  const handleCreate = async () => {
    if (!newTypeName.trim()) {
      soundService.play("refused");
      setError(t("create_type_modal.name_required"));
      return;
    }

    const amount = toThousandths(newTypeDefaultAmount);
    if (amount === null) {
      soundService.play("refused");
      setAmountError(tc("field.amount_invalid"));
      return;
    }

    setIsCreatingType(true);
    try {
      const result = await procedureTypeGateway.addProcedureType(newTypeName, amount, undefined);

      if (result.success && result.data) {
        logger.info("Procedure type created", { id: result.data.id, name: result.data.name });
        onSuccess(result.data);
        handleClose();
      } else {
        const { key, params } = formatProcedureError(result.error);
        soundService.play("refused");
        if (isAmountNegative(result.error)) setAmountError(t(key, params));
        else setError(t(key, params) || t("create_type_modal.error"));
        logger.error("Failed to create procedure type", { code: result.error.code });
      }
    } catch (err) {
      soundService.play("refused");
      setError(tc("error.unknown"));
      logger.error("Exception creating procedure type", { error: err });
    } finally {
      setIsCreatingType(false);
    }
  };

  return (
    <FormModal
      id="excel-create-procedure-type-modal"
      isOpen={isOpen}
      onClose={handleClose}
      title={t("create_type_modal.title")}
      maxWidth="max-w-md"
      maxHeight="max-h-[80vh]"
      footer={
        <div className="flex justify-end gap-2">
          <Button
            id="excel-create-procedure-type-cancel"
            variant="secondary"
            onClick={handleClose}
            disabled={isCreatingType}
          >
            {t("create_type_modal.cancel")}
          </Button>
          <Button
            id="excel-create-procedure-type-create"
            onClick={handleCreate}
            disabled={isCreatingType || !newTypeName.trim()}
            loading={isCreatingType}
          >
            {isCreatingType ? t("create_type_modal.creating") : t("create_type_modal.create")}
          </Button>
        </div>
      }
    >
      {error && <ErrorNotice id="create-type-error">{error}</ErrorNotice>}

      <TextField
        id="type-name"
        label={t("create_type_modal.name_label")}
        type="text"
        value={newTypeName}
        onChange={(e) => setNewTypeName(e.target.value)}
        placeholder={t("create_type_modal.name_placeholder")}
        disabled={isCreatingType}
      />

      <AmountField
        id="type-amount"
        label={t("create_type_modal.amount_label")}
        value={newTypeDefaultAmount}
        onChange={(amount) => {
          setNewTypeDefaultAmount(amount);
          setAmountError(null);
        }}
        disabled={isCreatingType}
        required
        error={amountError ?? undefined}
      />
    </FormModal>
  );
}
