import { BankEntryFormModal } from "../shared/BankEntryFormModal";
import { useAddBankTransferForm } from "./useAddBankTransferForm";

interface AddBankTransferModalProps {
  isOpen: boolean;
  onClose: () => void;
}

/**
 * #642 — the (+) window of the fund wires: a wire ticks its groups (R6) or, #712, the open
 * procedures of one fund (BSM-051); the amount is the selection's (R3). Abandoned or saved,
 * it starts empty next time.
 */
export function AddBankTransferModal({ isOpen, onClose }: AddBankTransferModalProps) {
  const form = useAddBankTransferForm(onClose);

  return (
    <BankEntryFormModal
      id="fund-wire-add"
      kind="fund"
      mode="add"
      isOpen={isOpen}
      onClose={() => {
        form.resetForm();
        onClose();
      }}
      isDirty={form.isDirty}
      transferDate={form.transferDate}
      onDateChange={form.setTransferDate}
      transferType="FUND_WIRE"
      bankAccount={form.bankAccount}
      bankAccountOptions={form.bankAccountOptions}
      onBankAccountChange={form.setBankAccount}
      scope={form.scope}
      onScopeChange={form.handleScopeChange}
      fundId={form.fundId}
      fundOptions={form.fundOptions}
      onFundChange={form.setFundId}
      selectedGroupIds={form.selectedGroupIds}
      selectedProcedureIds={form.selectedProcedureIds}
      onGroupsChange={form.handleFundGroupSelectionChange}
      onProceduresChange={form.handleProcedureSelectionChange}
      totalAmountMillis={form.totalAmountMillis}
      fieldErrors={form.fieldErrors}
      submitting={form.submitting}
      onSubmit={form.handleSubmit}
    />
  );
}
