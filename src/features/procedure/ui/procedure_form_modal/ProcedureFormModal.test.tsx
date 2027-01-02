import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { BankAccount, Fund, Procedure, ProcedureType, ReadPayment } from "@/bindings";
import { useCacheStore } from "@/infra/cache/store";
import { useEditedPatientStore } from "@/infra/patient/editedPatientStore";
import { makePatient } from "@/tests/patient.factory";
import { makeActions, makeListedProcedure } from "@/tests/procedure.factory";
import { toastService } from "@/ui/components/snackbar";
import { ProcedureFormModal } from "./ProcedureFormModal";

// --- Mocks ---

vi.mock("@/features/procedure/api/gateway", () => ({
  updateProcedure: vi.fn(),
  readAllProcedures: vi.fn(),
}));

vi.mock("../../overpayment/gateway", () => ({
  getProcedureRefundByRefundProcedure: vi.fn(),
  getLinkedRefund: vi.fn(),
}));

vi.mock("@/ui/components/snackbar", () => ({
  toastService: { show: vi.fn(), showSilently: vi.fn() },
}));

// The nested windows are other features' screens, tested by their own suites.
vi.mock("../../overpayment/cancel_refund_dialog/CancelRefundDialog", () => ({
  CancelRefundDialog: () => null,
}));
vi.mock("../../overpayment/record_overpayment_modal/RecordOverpaymentModal", () => ({
  RecordOverpaymentModal: () => null,
}));

// --- Test data ---

const PATIENT = makePatient({ id: "p1" }); // name: "Marie Dupont", ssn: "1234567890123"
const FUND: Fund = { id: "f1", fund_identifier: "CPAM", name: "CPAM France", temp_id: null };
const PROCEDURE_TYPE: ProcedureType = {
  id: "pt1",
  name: "Consultation",
  default_amount: 25000,
  category: null,
};
const BANK_ACCOUNT: BankAccount = {
  id: "ba1",
  name: "Main Account",
  iban: null,
};

const MOCK_PROCEDURE: Procedure = {
  id: "proc-1",
  patient_id: "p1",
  fund_id: null,
  procedure_type_id: "pt1",
  procedure_date: "2026-05-01",
  billed_amount: 5000,
  payment_method: "NONE",
  fund_reconciliation_date: "",

  confirmed_payment_date: "",
  payment_status: "CREATED",
  written_off_on: null,
  expected_payment_method: "FUND",
  paid_amount: null,
};

import * as procedureGateway from "@/features/procedure/api/gateway";
import * as overpaymentGateway from "../../overpayment/gateway";

// --- Setup ---

beforeEach(() => {
  useCacheStore.setState({
    patients: [PATIENT],
    funds: [FUND],
    procedureTypes: [PROCEDURE_TYPE],
    bankAccounts: [BANK_ACCOUNT],
  });
  vi.clearAllMocks();
  vi.mocked(overpaymentGateway.getLinkedRefund).mockResolvedValue({ success: true, data: null });
  vi.mocked(procedureGateway.readAllProcedures).mockResolvedValue({
    success: true,
    data: [makeListedProcedure(MOCK_PROCEDURE)],
  });
});

// --- Tests ---

describe("ProcedureFormModal — edit mode", () => {
  it("PRO-126: Save is enabled in edit mode with the type cleared", async () => {
    render(<ProcedureFormModal mode="edit" procedure={MOCK_PROCEDURE} isOpen onClose={vi.fn()} />);
    fireEvent.change(screen.getByLabelText("Procedure Type"), { target: { value: "" } });
    expect(screen.getByRole("button", { name: "Update" })).not.toBeDisabled();
  });

  it("num_s3 the amount of a procedure is cleared: the edit is refused at the field", async () => {
    const user = userEvent.setup();
    vi.mocked(procedureGateway.updateProcedure).mockResolvedValue({
      success: false,
      error: { code: "ProcedureInvalid", reasons: ["BilledAmountEmpty"] },
    });
    const onClose = vi.fn();
    render(<ProcedureFormModal mode="edit" procedure={MOCK_PROCEDURE} isOpen onClose={onClose} />);

    await user.clear(screen.getByLabelText("Amount"));
    await user.click(screen.getByRole("button", { name: "Update" }));

    expect(await screen.findByText("Enter a valid amount.")).toBeInTheDocument();
    expect(procedureGateway.updateProcedure).toHaveBeenCalledWith(
      expect.objectContaining({ billed_amount: null }),
    );
    expect(onClose).not.toHaveBeenCalled();
  });

  it("NUM-010: an edit that leaves the amount alone sends it as it was recorded", async () => {
    const user = userEvent.setup();
    vi.mocked(procedureGateway.updateProcedure).mockResolvedValue({
      success: true,
      data: { outcome: "Unchanged" },
    });
    const procedure = { ...MOCK_PROCEDURE, billed_amount: 42505 };
    render(<ProcedureFormModal mode="edit" procedure={procedure} isOpen onClose={vi.fn()} />);

    await user.click(screen.getByLabelText("Amount"));
    await user.tab();
    await user.click(screen.getByRole("button", { name: "Update" }));

    await waitFor(() => {
      expect(procedureGateway.updateProcedure).toHaveBeenCalledWith(
        expect.objectContaining({ billed_amount: 42505 }),
      );
    });
  });
});

describe("ProcedureFormModal — a procedure paid by its own cash payment", () => {
  const PAID: Procedure = {
    ...MOCK_PROCEDURE,
    payment_status: "DIRECTLY_PAID",
    payment_method: "CASH",
    confirmed_payment_date: "2026-05-01",
    paid_amount: 5000,
  };

  function open(paidOn = PAID.procedure_date) {
    render(
      <ProcedureFormModal
        mode="edit"
        procedure={PAID}
        payment={{ method: "CASH", date: paidOn }}
        isPaidByOwnCash
        actions={makeActions()}
        isOpen
        onClose={vi.fn()}
      />,
    );
  }

  it("PRO-363, PRC-040: it opens on cash, whatever method was expected", async () => {
    vi.mocked(procedureGateway.updateProcedure).mockResolvedValue({
      success: true,
      data: { outcome: "Unchanged" },
    });
    open();

    expect(screen.getByRole("button", { name: "Cash" })).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByRole("status")).toHaveTextContent(
      "Paid in cash on the procedure's date: the payment is recorded with the procedure.",
    );
    await userEvent.click(screen.getByRole("button", { name: "Update" }));
    expect(procedureGateway.updateProcedure).toHaveBeenCalledWith(
      expect.objectContaining({ expected_payment_method: "CASH" }),
    );
  });

  it("PRC-041: it says the day of a payment of another day", () => {
    open("2026-05-20");
    expect(screen.getByRole("status")).toHaveTextContent("Paid in cash on 20/05/2026.");
  });

  it("PRC-042: another method says that the payment goes", async () => {
    open();
    await userEvent.click(screen.getByRole("button", { name: "Check" }));
    expect(screen.getByRole("status")).toHaveTextContent(
      "The cash payment will be deleted, and the procedure will await its payment.",
    );
  });

  it("PRC-043: no amount says that the payment goes", async () => {
    open();
    const amount = screen.getByLabelText("Amount");
    await userEvent.clear(amount);
    await userEvent.type(amount, "0");
    await userEvent.tab();
    expect(screen.getByRole("status")).toHaveTextContent("The cash payment will be deleted.");
  });
});

// Covers handleCancelRefundClick in refund mode (REF-210): resolve the source
// procedure via the refund procedure id, then branch on the typed result.
describe("ProcedureFormModal — refund mode (Cancel Refund / F27 typed-error pipeline)", () => {
  const REFUND_PROCEDURE: Procedure = { ...MOCK_PROCEDURE, payment_status: "OVERPAYMENT_REFUND" };

  const mockResolve = vi.mocked(overpaymentGateway.getProcedureRefundByRefundProcedure);
  const mockToast = vi.mocked(toastService.show);

  function renderRefund() {
    return render(
      <ProcedureFormModal mode="refund" procedure={REFUND_PROCEDURE} isOpen onClose={vi.fn()} />,
    );
  }

  // Enabled once the refund is known not to be a linked one (REF-256).
  async function clickCancelRefund() {
    const button = screen.getByRole("button", { name: "Cancel Refund" });
    await waitFor(() => expect(button).toBeEnabled());
    await userEvent.click(button);
  }

  it("a refund procedure is shown with nothing to save (#442)", () => {
    renderRefund();

    expect(screen.getByRole("button", { name: "Cancel Refund" })).toBeInTheDocument();
    for (const submit of ["add", "update", "save-type"]) {
      expect(document.getElementById(`procedure-form-modal-${submit}`)).toBeNull();
    }
  });

  it("opens the cancel dialog when the source procedure resolves", async () => {
    mockResolve.mockResolvedValue({
      success: true,
      data: {
        id: "refund-link-1",
        source_procedure_id: "source-1",
        refund_procedure_id: "proc-1",
        refund_date: "2026-05-01",
        reason: null,
        previous_payment_status: "FUND_PAID",
      },
    });
    renderRefund();

    await clickCancelRefund();

    await waitFor(() => {
      expect(mockResolve).toHaveBeenCalledWith("proc-1");
    });
    expect(mockToast).not.toHaveBeenCalled();
  });

  it("shows the formatted typed-error toast when resolution fails (my F27 branch)", async () => {
    mockResolve.mockResolvedValue({
      success: false,
      error: { code: "RefundRecordNotFound" },
    });
    renderRefund();

    await clickCancelRefund();

    await waitFor(() => {
      expect(mockToast).toHaveBeenCalledWith(
        "error",
        "No overpayment record found for this procedure.",
      );
    });
  });

  it("shows the unknown-error toast when resolution succeeds with no record (else arm)", async () => {
    mockResolve.mockResolvedValue({ success: true, data: null });
    renderRefund();

    await clickCancelRefund();

    await waitFor(() => {
      expect(mockToast).toHaveBeenCalledWith("error", expect.any(String));
    });
  });

  it("shows an error toast when the gateway throws (catch arm)", async () => {
    mockResolve.mockRejectedValue(new Error("network down"));
    renderRefund();

    await clickCancelRefund();

    await waitFor(() => {
      expect(mockToast).toHaveBeenCalledWith("error", "An unexpected error occurred.");
    });
  });
});

describe("ProcedureFormModal — view mode saves a changed procedure type (DEBT-062, PRO-190)", () => {
  const OTHER_TYPE: ProcedureType = {
    id: "pt2",
    name: "Échographie",
    default_amount: 56000,
    category: null,
  };
  const RECONCILED: Procedure = { ...MOCK_PROCEDURE, payment_status: "RECONCILED" };
  const FUND_PAID: Procedure = { ...MOCK_PROCEDURE, payment_status: "FUND_PAID" };

  beforeEach(() => {
    useCacheStore.setState({ procedureTypes: [PROCEDURE_TYPE, OTHER_TYPE] });
  });

  function renderView(
    procedure: Procedure,
    onClose = vi.fn(),
    onSuccess = vi.fn(),
    actions = makeActions({ can_edit: false }),
  ) {
    render(
      <ProcedureFormModal
        mode="view"
        procedure={procedure}
        actions={actions}
        isOpen
        onClose={onClose}
        onSuccess={onSuccess}
      />,
    );
    return { onClose, onSuccess };
  }

  it("DEBT-062: saving sends the new type and closes the modal", async () => {
    vi.mocked(procedureGateway.updateProcedure).mockResolvedValue({
      success: true,
      data: { outcome: "Updated", procedure: { ...RECONCILED, procedure_type_id: "pt2" } },
    });
    const { onClose, onSuccess } = renderView(RECONCILED);

    fireEvent.change(screen.getByLabelText("Procedure Type"), { target: { value: "pt2" } });
    await userEvent.click(screen.getByRole("button", { name: "Update" }));

    await waitFor(() => {
      expect(procedureGateway.updateProcedure).toHaveBeenCalledWith(
        expect.objectContaining({ id: "proc-1", procedure_type_id: "pt2" }),
      );
    });
    expect(onSuccess).toHaveBeenCalled();
    expect(onClose).toHaveBeenCalled();
  });

  it("DEBT-062: a failed save keeps the modal open and shows an error", async () => {
    vi.mocked(procedureGateway.updateProcedure).mockResolvedValue({
      success: false,
      error: { code: "ProcedureTypeNotFound", procedure_type_id: "pt2" },
    });
    const { onClose } = renderView(RECONCILED);

    await userEvent.click(screen.getByRole("button", { name: "Update" }));

    await waitFor(() => {
      expect(toastService.show).toHaveBeenCalledWith("error", expect.any(String));
    });
    expect(onClose).not.toHaveBeenCalled();
  });

  it("PRO-190: a successful save shows the success snackbar", async () => {
    vi.mocked(procedureGateway.updateProcedure).mockResolvedValue({
      success: true,
      data: { outcome: "Updated", procedure: RECONCILED },
    });
    renderView(RECONCILED);

    await userEvent.click(screen.getByRole("button", { name: "Update" }));

    await waitFor(() => {
      expect(toastService.show).toHaveBeenCalledWith("success", expect.any(String));
    });
  });

  it("PRO-190: the save button is disabled while saving", async () => {
    vi.mocked(procedureGateway.updateProcedure).mockReturnValue(new Promise(() => {}));
    renderView(RECONCILED);

    await userEvent.click(screen.getByRole("button", { name: "Update" }));

    expect(screen.getByRole("button", { name: "Updating..." })).toBeDisabled();
  });

  it("PRO-190: a thrown call keeps the modal open, shows an error and frees the button", async () => {
    vi.mocked(procedureGateway.updateProcedure).mockRejectedValue(new Error("ipc down"));
    const { onClose } = renderView(RECONCILED);

    await userEvent.click(screen.getByRole("button", { name: "Update" }));

    await waitFor(() => {
      expect(toastService.show).toHaveBeenCalledWith("error", "An unexpected error occurred.");
    });
    expect(screen.getByRole("button", { name: "Update" })).toBeEnabled();
    expect(onClose).not.toHaveBeenCalled();
  });

  it("PRO-190: every field but the type is read-only, the patient with the SSN", () => {
    renderView(RECONCILED);

    expect(screen.getByLabelText("Patient")).toHaveAttribute("readonly");
    expect(screen.getByLabelText("Patient")).toHaveValue("Marie Dupont (1234567890123)");
    expect(screen.getByLabelText("Fund")).toHaveAttribute("readonly");
    expect(screen.getByLabelText("Procedure Date")).toHaveAttribute("readonly");
    expect(screen.getByLabelText("Amount")).toHaveAttribute("readonly");
    expect(screen.getByLabelText("Procedure Type")).not.toHaveAttribute("readonly");
    expect(screen.getAllByRole("textbox")).toHaveLength(4);
  });

  it("DEBT-062: a procedure that may be refunded offers both Refund and Update", () => {
    const actions = makeActions({ can_edit: false, can_refund: true });
    renderView(FUND_PAID, vi.fn(), vi.fn(), actions);

    expect(screen.getByRole("button", { name: "Refund" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Update" })).toBeInTheDocument();
  });
});

describe("ProcedureFormModal — an imported procedure is refunded from its edit window (REF-S7)", () => {
  it("offers Refund beside Update", () => {
    useCacheStore.setState({ bankAccounts: [BANK_ACCOUNT] });
    render(
      <ProcedureFormModal
        mode="edit"
        procedure={{ ...MOCK_PROCEDURE, payment_status: "IMPORT_FUND_PAID", paid_amount: 3000 }}
        actions={makeActions({ can_refund: true })}
        isOpen
        onClose={vi.fn()}
      />,
    );

    expect(screen.getByRole("button", { name: "Refund" })).toBeEnabled();
    expect(screen.getByRole("button", { name: "Update" })).toBeInTheDocument();
  });
});

describe("ProcedureFormModal — refund button without a bank account (REF-070)", () => {
  it("explains itself in words, never a raw key", () => {
    useCacheStore.setState({ bankAccounts: [] });
    render(
      <ProcedureFormModal
        mode="view"
        procedure={{ ...MOCK_PROCEDURE, payment_status: "FUND_PAID" }}
        actions={makeActions({ can_edit: false, can_refund: true })}
        isOpen
        onClose={vi.fn()}
      />,
    );
    const button = screen.getByRole("button", { name: "Refund" });
    expect(button).toBeDisabled();
    expect(button.parentElement).toHaveAttribute(
      "title",
      "A bank account must be created before recording a refund.",
    );
  });
});

// #391 (REF-190): an Overpaid procedure's partial edit follows PRO-121 and PRO-122.
describe("ProcedureFormModal — overpaid mode (REF-190)", () => {
  const OVERPAID: Procedure = { ...MOCK_PROCEDURE, payment_status: "OVERPAID" };

  function renderOverpaid(onClose = vi.fn(), onSuccess = vi.fn()) {
    render(
      <ProcedureFormModal
        mode="overpaid"
        procedure={OVERPAID}
        isOpen
        onClose={onClose}
        onSuccess={onSuccess}
      />,
    );
    return { onClose, onSuccess };
  }

  it("PRO-121: an unchanged type closes the modal with no snackbar", async () => {
    vi.mocked(procedureGateway.updateProcedure).mockResolvedValue({
      success: true,
      data: { outcome: "Unchanged" },
    });
    const { onClose, onSuccess } = renderOverpaid();

    await userEvent.click(screen.getByRole("button", { name: "Update" }));

    await waitFor(() => expect(onClose).toHaveBeenCalled());
    expect(onSuccess).not.toHaveBeenCalled();
    expect(toastService.show).not.toHaveBeenCalledWith("success", expect.anything());
  });

  it("PRO-122: an empty type refused by the backend shows its message under the field", async () => {
    vi.mocked(procedureGateway.updateProcedure).mockResolvedValue({
      success: false,
      error: { code: "ProcedureInvalid", reasons: ["ProcedureTypeIdEmpty"] },
    });
    const { onClose } = renderOverpaid();

    await userEvent.click(screen.getByRole("button", { name: "Update" }));

    expect(await screen.findByText("Choose a procedure type.")).toBeInTheDocument();
    expect(onClose).not.toHaveBeenCalled();
  });

  it("REF-190: every field but the type is read-only; Cancel Refund, no Delete", () => {
    renderOverpaid();

    expect(screen.getByLabelText("Patient")).toHaveAttribute("readonly");
    expect(screen.getByLabelText("Procedure Date")).toHaveAttribute("readonly");
    expect(screen.getByLabelText("Amount")).toHaveAttribute("readonly");
    expect(screen.getByLabelText("Procedure Type")).not.toHaveAttribute("readonly");
    expect(screen.getByRole("button", { name: "Cancel Refund" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Delete" })).not.toBeInTheDocument();
  });
});

describe("ProcedureFormModal — the search fields show what is saved (#1153)", () => {
  const leave = () => userEvent.click(screen.getByLabelText("Amount"));

  it("shows the patient held again when another name is typed and none is picked", async () => {
    render(<ProcedureFormModal mode="edit" procedure={MOCK_PROCEDURE} isOpen onClose={vi.fn()} />);
    const patient = screen.getByLabelText("Patient");
    await userEvent.clear(patient);
    await userEvent.type(patient, "Someone else");

    await leave();

    await waitFor(() => expect(patient).toHaveValue("Marie Dupont (1234567890123)"));
  });
});

describe("ProcedureFormModal — how the procedure is paid (#1282)", () => {
  function renderWith(
    mode: "edit" | "view",
    payment: ReadPayment,
    can_change_expected_payment_method: boolean,
  ) {
    render(
      <ProcedureFormModal
        mode={mode}
        procedure={{ ...MOCK_PROCEDURE, expected_payment_method: "CHECK" }}
        payment={payment}
        actions={makeActions({ can_change_expected_payment_method })}
        isOpen
        onClose={vi.fn()}
      />,
    );
  }

  it("PRO-253: another method chosen is sent, the one recorded shown first", async () => {
    vi.mocked(procedureGateway.updateProcedure).mockResolvedValue({
      success: true,
      data: { outcome: "Unchanged" },
    });
    renderWith("edit", { method: "CHECK", date: null }, true);
    expect(screen.getByRole("button", { name: "Check" })).toHaveAttribute("aria-pressed", "true");

    await userEvent.click(screen.getByRole("button", { name: "Card" }));
    await userEvent.click(screen.getByRole("button", { name: "Update" }));

    await waitFor(() =>
      expect(procedureGateway.updateProcedure).toHaveBeenCalledWith(
        expect.objectContaining({ expected_payment_method: "BANK_CARD" }),
      ),
    );
  });

  it.each(["edit", "view"] as const)(
    "PRO-334, PRO-335: a paid procedure shows its payment, with no choice left (%s)",
    (mode) => {
      renderWith(mode, { method: "CASH", date: "2026-05-12" }, false);

      expect(screen.queryByRole("group", { name: "Payment method" })).toBeNull();
      expect(screen.getByLabelText("Payment method")).toHaveValue("Cash");
      expect(screen.getByLabelText<HTMLInputElement>("Payment date").value).toMatch(/12.*2026/);
    },
  );

  it("PRO-334: a payment still expected shows no date", () => {
    renderWith("view", { method: "FUND", date: null }, false);

    expect(screen.getByLabelText("Payment method")).toHaveValue("Fund");
    expect(screen.queryByLabelText("Payment date")).toBeNull();
  });
});

describe("PRC-016 — the patient corrected from the procedure", () => {
  const patientAsked = () => useEditedPatientStore.getState().patientId;
  const askPatient = () => userEvent.click(screen.getByRole("button", { name: "Edit patient" }));
  /** What a save does: the event of the backend reads the patients again, then it closes. */
  const savePatient = () =>
    act(() => {
      useCacheStore.setState({
        patients: [{ ...PATIENT, name: "Marie Exemple", ssn: "2000000000001" }],
      });
      useEditedPatientStore.getState().close();
    });

  beforeEach(() => {
    useEditedPatientStore.setState({ patientId: null });
  });

  it("PRC-S11: what was typed stays, and the new name and SSN are shown", async () => {
    vi.mocked(procedureGateway.updateProcedure).mockResolvedValue({
      success: true,
      data: makeListedProcedure(MOCK_PROCEDURE),
    } as never);
    render(<ProcedureFormModal mode="edit" procedure={MOCK_PROCEDURE} isOpen onClose={vi.fn()} />);
    const amount = screen.getByLabelText<HTMLInputElement>("Amount");
    await userEvent.clear(amount);
    await userEvent.type(amount, "52,50");

    await askPatient();
    expect(patientAsked()).toBe("p1");
    savePatient();

    expect(screen.getByDisplayValue("Marie Exemple (2000000000001)")).toBeInTheDocument();
    expect(amount.value).toBe("52,50");
    await userEvent.click(screen.getByRole("button", { name: "Update" }));
    expect(procedureGateway.updateProcedure).toHaveBeenCalledWith(
      expect.objectContaining({ patient_id: "p1", billed_amount: 52500 }),
    );
  });

  it("what was typed stays after a cancel too", async () => {
    render(<ProcedureFormModal mode="edit" procedure={MOCK_PROCEDURE} isOpen onClose={vi.fn()} />);
    const amount = screen.getByLabelText<HTMLInputElement>("Amount");
    await userEvent.clear(amount);
    await userEvent.type(amount, "52,50");

    await askPatient();
    act(() => useEditedPatientStore.getState().close());

    expect(amount.value).toBe("52,50");
  });

  it("PRC-S12: it is there on a paid procedure, closed then without a change", async () => {
    const paid: Procedure = { ...MOCK_PROCEDURE, payment_status: "FUND_PAID", paid_amount: 5000 };
    const onClose = vi.fn();
    render(
      <ProcedureFormModal
        mode="view"
        procedure={paid}
        payment={{ method: "FUND", date: "2026-05-20" }}
        actions={makeActions({ can_edit: false, can_change_expected_payment_method: false })}
        isOpen
        onClose={onClose}
      />,
    );

    await askPatient();
    expect(patientAsked()).toBe("p1");
    savePatient();

    expect(screen.getByDisplayValue("Marie Exemple (2000000000001)")).toBeInTheDocument();
    await userEvent.click(document.getElementById("procedure-form-modal-close") as HTMLElement);
    expect(onClose).toHaveBeenCalled();
    expect(procedureGateway.updateProcedure).not.toHaveBeenCalled();
  });
});
