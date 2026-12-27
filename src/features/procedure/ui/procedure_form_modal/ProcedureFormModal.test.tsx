import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { BankAccount, Fund, Procedure, ProcedureType } from "@/bindings";
import { useCacheStore } from "@/infra/cache/store";
import { makePatient } from "@/tests/patient.factory";
import { makeActions, makeListedProcedure } from "@/tests/procedure.factory";
import { toastService } from "@/ui/components/snackbar";
import { ProcedureFormModal } from "./ProcedureFormModal";

// --- Mocks ---

vi.mock("@/features/procedure/api/gateway", () => ({
  addProcedure: vi.fn(),
  updateProcedure: vi.fn(),
  createNewPatient: vi.fn(),
  readAllProcedures: vi.fn(),
}));

vi.mock("../../overpayment/gateway", () => ({
  getProcedureRefundByRefundProcedure: vi.fn(),
  getLinkedRefund: vi.fn(),
}));

vi.mock("@/ui/components/snackbar", () => ({
  toastService: { show: vi.fn() },
}));

// The nested windows are other features' screens, tested by their own suites.
vi.mock("../form/CreatePatientForm", () => ({ CreatePatientForm: () => null }));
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
  vi.mocked(procedureGateway.addProcedure).mockResolvedValue({
    success: true,
    data: MOCK_PROCEDURE,
  });
  vi.mocked(procedureGateway.readAllProcedures).mockResolvedValue({
    success: true,
    data: [makeListedProcedure(MOCK_PROCEDURE)],
  });
});

// The real ComboboxField (#807): the user types, then clicks the option it lists.
async function pick(label: string, typed: string, option: string) {
  await userEvent.type(screen.getByLabelText(label), typed);
  await userEvent.click(await screen.findByRole("option", { name: option }));
}

// The real DateField shows and reads the date as fr-FR (dd/mm/yyyy).
function enterDate(display: string) {
  fireEvent.change(screen.getByLabelText("Procedure Date"), { target: { value: display } });
}

function renderCreate(onClose = vi.fn()) {
  return render(<ProcedureFormModal mode="create" isOpen onClose={onClose} />);
}

// --- Tests ---

describe("ProcedureFormModal — create mode (ComboboxField wiring)", () => {
  it("renders patient ComboboxField populated with store patients", async () => {
    renderCreate();
    // Patient label comes from formatPatientLabel: "name (ssn)"
    await userEvent.type(screen.getByLabelText("Patient"), "Marie");
    expect(
      await screen.findByRole("option", { name: "Marie Dupont (1234567890123)" }),
    ).toBeInTheDocument();
  });

  it("renders fund ComboboxField populated with store funds", async () => {
    renderCreate();
    await userEvent.type(screen.getByLabelText("Fund"), "CP");
    expect(await screen.findByRole("option", { name: "CPAM" })).toBeInTheDocument();
  });

  it("offers first the patient whose whole name is typed, one with an SSN before a namesake", async () => {
    const named = (id: string, name: string, ssn: string | null) => ({
      ...makePatient({ id }),
      name,
      ssn,
    });
    const close = ["a", "b", "c", "d", "e", "f", "g"].map((end, i) =>
      named(end, `Dupont${end}`, `100000000000${i}`),
    );
    useCacheStore.setState({
      patients: [...close, named("bare", "Dupont", null), named("full", "Dupont", "2000000000000")],
    });
    renderCreate();

    await userEvent.type(screen.getByLabelText("Patient"), "dupont");

    const offered = (await screen.findAllByRole("option")).map((option) => option.textContent);
    expect(offered.slice(0, 2)).toEqual(["Dupont (2000000000000)", "Dupont"]);
  });

  it("PRO-126: Save is enabled in edit mode with the type cleared", async () => {
    render(<ProcedureFormModal mode="edit" procedure={MOCK_PROCEDURE} isOpen onClose={vi.fn()} />);
    fireEvent.change(screen.getByLabelText("Procedure Type"), { target: { value: "" } });
    expect(screen.getByRole("button", { name: "Update" })).not.toBeDisabled();
  });

  it("PRO-120: Save is enabled on an empty form", () => {
    renderCreate();
    expect(screen.getByRole("button", { name: "Add Procedure" })).not.toBeDisabled();
  });

  it("submitting calls addProcedure with patientId, null fund, procedureTypeId, date", async () => {
    const user = userEvent.setup();
    renderCreate();

    await pick("Patient", "Marie", "Marie Dupont (1234567890123)");
    await user.selectOptions(screen.getByLabelText("Procedure Type"), "pt1");
    enterDate("01/05/2026");

    await user.click(screen.getByRole("button", { name: "Add Procedure" }));

    await waitFor(() => {
      expect(procedureGateway.addProcedure).toHaveBeenCalledWith(
        "p1",
        null,
        "pt1",
        "2026-05-01",
        25000,
      );
    });
  });

  it("num_s1 a third decimal is rounded: the field shows what is recorded", async () => {
    const user = userEvent.setup();
    renderCreate();
    await pick("Patient", "Marie", "Marie Dupont (1234567890123)");
    await user.selectOptions(screen.getByLabelText("Procedure Type"), "pt1");
    enterDate("01/05/2026");

    await user.clear(screen.getByLabelText("Amount"));
    await user.type(screen.getByLabelText("Amount"), "42,505");
    await user.tab();
    expect(screen.getByLabelText("Amount")).toHaveValue("42,51");
    await user.click(screen.getByRole("button", { name: "Add Procedure" }));

    await waitFor(() => {
      expect(procedureGateway.addProcedure).toHaveBeenCalledWith(
        "p1",
        null,
        "pt1",
        "2026-05-01",
        42510,
      );
    });
  });

  it.each(["12,50 €", "12abc", "1.234,50", "abc", ""])(
    "num_s2 the amount '%s' is refused at its field, never sent as another one",
    async (typed) => {
      const user = userEvent.setup();
      vi.mocked(procedureGateway.addProcedure).mockResolvedValue({
        success: false,
        error: { code: "ProcedureInvalid", reasons: ["BilledAmountEmpty"] },
      });
      const onClose = vi.fn();
      renderCreate(onClose);
      await pick("Patient", "Marie", "Marie Dupont (1234567890123)");
      await user.selectOptions(screen.getByLabelText("Procedure Type"), "pt1");
      enterDate("01/05/2026");
      const amount = screen.getByLabelText("Amount");
      await user.clear(amount);
      if (typed) await user.type(amount, typed);

      await user.click(screen.getByRole("button", { name: "Add Procedure" }));

      expect(await screen.findByText("Enter a valid amount.")).toBeInTheDocument();
      expect(procedureGateway.addProcedure).toHaveBeenCalledWith(
        "p1",
        null,
        "pt1",
        "2026-05-01",
        null,
      );
      expect(onClose).not.toHaveBeenCalled();

      await user.clear(amount);
      await user.type(amount, "12,50");
      expect(screen.queryByText("Enter a valid amount.")).not.toBeInTheDocument();
    },
  );

  it("NUM-013: a typed 0 is an amount", async () => {
    const user = userEvent.setup();
    renderCreate();
    await user.type(screen.getByLabelText("Amount"), "0");
    await user.click(screen.getByRole("button", { name: "Add Procedure" }));

    await waitFor(() => {
      expect(procedureGateway.addProcedure).toHaveBeenCalledWith("", null, "", "", 0);
    });
  });

  it.each([
    ["a type", () => userEvent.selectOptions(screen.getByLabelText("Procedure Type"), "pt1")],
    ["a patient", () => pick("Patient", "Marie", "Marie Dupont (1234567890123)")],
  ])("NUM-012: an unreadable amount stays as typed when %s is chosen", async (_, choose) => {
    useCacheStore.setState({ patients: [{ ...PATIENT, latest_procedure_amount: 40000 }] });
    renderCreate();
    await userEvent.type(screen.getByLabelText("Amount"), "12,50 €");

    await choose();

    expect(screen.getByLabelText("Amount")).toHaveValue("12,50 €");
  });

  it("an unreadable amount once deleted is filled in again by the type", async () => {
    const user = userEvent.setup();
    renderCreate();
    await user.type(screen.getByLabelText("Amount"), "12,50 €");
    await user.clear(screen.getByLabelText("Amount"));

    await user.selectOptions(screen.getByLabelText("Procedure Type"), "pt1");

    expect(screen.getByLabelText("Amount")).toHaveValue("25,00");
  });

  it("the window reopened after an unreadable amount fills the amount in again", async () => {
    const { rerender } = renderCreate();
    await userEvent.type(screen.getByLabelText("Amount"), "12,50 €");
    rerender(<ProcedureFormModal mode="create" isOpen={false} onClose={vi.fn()} />);
    rerender(<ProcedureFormModal mode="create" isOpen onClose={vi.fn()} />);
    expect(screen.getByLabelText("Amount")).toHaveValue("");

    await userEvent.selectOptions(screen.getByLabelText("Procedure Type"), "pt1");

    expect(screen.getByLabelText("Amount")).toHaveValue("25,00");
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

  it("selecting a fund includes fundId in addProcedure call", async () => {
    const user = userEvent.setup();
    renderCreate();

    await pick("Patient", "Marie", "Marie Dupont (1234567890123)");
    await pick("Fund", "CP", "CPAM");
    await user.selectOptions(screen.getByLabelText("Procedure Type"), "pt1");
    enterDate("01/05/2026");

    await user.click(screen.getByRole("button", { name: "Add Procedure" }));

    await waitFor(() => {
      expect(procedureGateway.addProcedure).toHaveBeenCalledWith(
        "p1",
        "f1",
        "pt1",
        "2026-05-01",
        25000,
      );
    });
  });

  it("PRO-120: a refused submit shows each reason under its field", async () => {
    vi.mocked(procedureGateway.addProcedure).mockResolvedValueOnce({
      success: false,
      error: { code: "ProcedureInvalid", reasons: ["PatientIdEmpty", "ProcedureDateEmpty"] },
    });
    renderCreate();
    await userEvent.selectOptions(screen.getByLabelText("Procedure Type"), "pt1");

    await userEvent.click(screen.getByRole("button", { name: "Add Procedure" }));

    expect(await screen.findByText("Choose a patient.")).toBeInTheDocument();
    expect(screen.getByText("Enter the procedure date.")).toBeInTheDocument();
    expect(procedureGateway.addProcedure).toHaveBeenCalledTimes(1);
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

  it("saves no fund once the fund is emptied", async () => {
    renderCreate();
    await pick("Patient", "Marie", "Marie Dupont (1234567890123)");
    await pick("Fund", "CP", "CPAM");
    fireEvent.change(screen.getByLabelText("Procedure Type"), { target: { value: "pt1" } });
    enterDate("01/05/2026");
    await userEvent.clear(screen.getByLabelText("Fund"));
    await leave();

    fireEvent.submit(document.getElementById("procedure-form") as HTMLFormElement);

    await waitFor(() => expect(procedureGateway.addProcedure).toHaveBeenCalled());
    expect(vi.mocked(procedureGateway.addProcedure).mock.calls[0]?.[1]).toBeNull();
  });
});

describe("ProcedureFormModal — a new procedure starts clean (#1158)", () => {
  const HUGO = "Hugo Durand (1111111111111)";
  const LUCIE = "Lucie Martin (2222222222222)";
  const LEA = "Léa Fontaine (3333333333333)";

  beforeEach(() => {
    useCacheStore.setState({
      patients: [
        {
          ...makePatient({
            id: "hugo",
            latest_fund: "f1",
            latest_procedure_type: "pt1",
            latest_procedure_amount: 42500,
          }),
          name: "Hugo Durand",
          ssn: "1111111111111",
        },
        {
          ...makePatient({
            id: "lucie",
            latest_fund: "f2",
            latest_procedure_type: "pt2",
            latest_procedure_amount: 30000,
          }),
          name: "Lucie Martin",
          ssn: "2222222222222",
        },
        { ...makePatient({ id: "lea" }), name: "Léa Fontaine", ssn: "3333333333333" },
      ],
      funds: [FUND, { id: "f2", fund_identifier: "MGEN", name: "MGEN", temp_id: null }],
      procedureTypes: [
        PROCEDURE_TYPE,
        { id: "pt2", name: "Radio", default_amount: 50000, category: null },
      ],
    });
  });

  async function changePatient(typed: string, option: string) {
    await userEvent.clear(screen.getByLabelText("Patient"));
    await pick("Patient", typed, option);
  }

  const shown = () => ({
    fund: (screen.getByLabelText("Fund") as HTMLInputElement).value,
    type: (screen.getByLabelText("Procedure Type") as HTMLSelectElement).value,
    amount: (screen.getByLabelText("Amount") as HTMLInputElement).value,
  });

  it("another patient replaces the values pre-filled from the first", async () => {
    renderCreate();
    await pick("Patient", "Hugo", HUGO);
    expect(shown()).toEqual({ fund: "CPAM", type: "pt1", amount: "42,50" });

    await changePatient("Lucie", LUCIE);

    expect(shown()).toEqual({ fund: "MGEN", type: "pt2", amount: "30,00" });
  });

  it("a patient without a procedure empties the values pre-filled from the first", async () => {
    renderCreate();
    await pick("Patient", "Hugo", HUGO);

    await changePatient("Léa", LEA);

    expect(shown()).toEqual({ fund: "", type: "", amount: "" });
  });

  it("another patient leaves what the user entered", async () => {
    renderCreate();
    await pick("Patient", "Hugo", HUGO);
    await userEvent.clear(screen.getByLabelText("Fund"));
    await pick("Fund", "MG", "MGEN");
    fireEvent.change(screen.getByLabelText("Procedure Type"), { target: { value: "pt2" } });
    await userEvent.clear(screen.getByLabelText("Amount"));
    await userEvent.type(screen.getByLabelText("Amount"), "12");
    await userEvent.tab();
    const entered = shown();

    await changePatient("Léa", LEA);

    expect(shown()).toEqual(entered);
    expect(entered).toMatchObject({ fund: "MGEN", type: "pt2" });
  });

  it("opens empty after a cancelled entry", async () => {
    const props = { mode: "create" as const, onClose: vi.fn() };
    const { rerender } = render(<ProcedureFormModal {...props} isOpen />);
    await pick("Patient", "Hugo", HUGO);

    rerender(<ProcedureFormModal {...props} isOpen={false} />);
    rerender(<ProcedureFormModal {...props} isOpen />);

    expect(screen.getByLabelText("Patient")).toHaveValue("");
    expect(screen.getByLabelText("Procedure Date")).toHaveValue("");
    expect(shown()).toEqual({ fund: "", type: "", amount: "" });
  });
});
