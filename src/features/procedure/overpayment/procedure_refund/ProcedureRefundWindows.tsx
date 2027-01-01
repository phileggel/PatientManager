import type { Patient, Procedure } from "@/bindings";
import { formatPatientLabel } from "../../model";
import { CancelRefundDialog } from "../cancel_refund_dialog/CancelRefundDialog";
import { LinkRefundModal } from "../link_refund_modal/LinkRefundModal";
import { RecordOverpaymentModal } from "../record_overpayment_modal/RecordOverpaymentModal";
import type { ProcedureRefund } from "./useProcedureRefund";

interface ProcedureRefundWindowsProps {
  refund: Pick<ProcedureRefund, "openWindow" | "closeWindow" | "handleDone"> &
    Partial<Pick<ProcedureRefund, "linkedRefund">>;
  procedure: Procedure;
  patient: Patient | null | undefined;
}

/** The window a refund's action opens, above the procedure's or above the list. */
export function ProcedureRefundWindows({
  refund,
  procedure,
  patient,
}: ProcedureRefundWindowsProps) {
  const { openWindow, linkedRefund, closeWindow, handleDone } = refund;

  if (openWindow === null) return null;
  if (openWindow === "refund") {
    return (
      <RecordOverpaymentModal
        isOpen
        sourceProcedure={procedure}
        patientLabel={patient ? formatPatientLabel(patient) : "—"}
        onClose={closeWindow}
        onSuccess={handleDone}
      />
    );
  }
  if (openWindow === "link") {
    return (
      <LinkRefundModal
        line={procedure}
        patientName={patient?.name ?? "—"}
        onClose={closeWindow}
        onSuccess={handleDone}
      />
    );
  }
  return (
    <CancelRefundDialog
      isOpen
      sourceProcedureId={openWindow.cancelOf}
      linkedRefund={linkedRefund ?? null}
      onClose={closeWindow}
      onSuccess={handleDone}
    />
  );
}
