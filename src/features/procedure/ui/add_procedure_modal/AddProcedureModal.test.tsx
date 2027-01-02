import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Fund, Patient, Procedure, ProcedureInvalidReason } from "@/bindings";
import { useCacheStore } from "@/infra/cache/store";
import { useRecordedPatientsStore } from "@/infra/patient/recordedPatientsStore";
import { makePatient } from "@/tests/patient.factory";
import { makeProcedure, makeProcedureType } from "@/tests/procedure.factory";

const mockToastShow = vi.hoisted(() => vi.fn());

vi.mock("@/features/procedure/api/gateway", () => ({
  addProcedure: vi.fn(),
  createNewPatient: vi.fn(),
  chooseRecordedPatient: vi.fn(),
}));
vi.mock("@/ui/components/snackbar/toastService", () => ({
  toastService: { show: mockToastShow },
}));

import * as gateway from "@/features/procedure/api/gateway";
import { soundService } from "@/ui/sound/soundService";
import { AddProcedureModal } from "./AddProcedureModal";

const FUNDS: Fund[] = [
  { id: "f1", fund_identifier: "931", name: "Caisse Nord", temp_id: null },
  { id: "f2", fund_identifier: "750", name: "Mutuelle", temp_id: null },
];
const TYPES = [
  makeProcedureType({ id: "consultation", name: "Consultation", default_amount: 45000 }),
  makeProcedureType({ id: "bilan", name: "Bilan", default_amount: 60000 }),
  makeProcedureType({ id: "visite", name: "Visite", default_amount: 38000 }),
];

const patient = (name: string, latest: Parameters<typeof makePatient>[0] = {}): Patient => ({
  ...makePatient({ id: name.toLowerCase(), ...latest }),
  name,
  ssn: null,
});
const last = (fund: string | null, type: string | null, amount: number) => ({
  latest_fund: fund,
  latest_procedure_type: type,
  latest_procedure_amount: amount,
});
const PATIENTS = [
  patient("Claire", last("f1", "consultation", 45000)),
  patient("Hugo", last("f2", "bilan", 60000)),
  patient("Emma", last("f1", "visite", 38000)),
  patient("Ines", last("f2", "bilan", 60000)),
  // As a statement leaves a patient known by it alone: no type (PRO-263).
  patient("Lucie", last("f2", null, 60000)),
];

beforeEach(() => {
  vi.clearAllMocks();
  localStorage.clear();
  vi.useFakeTimers({ toFake: ["Date"], now: new Date(2026, 11, 28, 9) });
  useCacheStore.setState({ patients: PATIENTS, funds: FUNDS, procedureTypes: TYPES });
  vi.mocked(gateway.addProcedure).mockImplementation(
    async (patientId, fundId, typeId, date, amount) => ({
      success: true,
      data: makeProcedure({
        id: "added",
        patient_id: patientId,
        fund_id: fundId,
        procedure_type_id: typeId,
        procedure_date: date,
        billed_amount: amount ?? 0,
      }),
    }),
  );
});

afterEach(() => {
  vi.useRealTimers();
});

function open() {
  const onAdded = vi.fn();
  const onClose = vi.fn();
  const { unmount } = render(<AddProcedureModal onAdded={onAdded} onClose={onClose} />);
  return { onAdded, onClose, close: unmount };
}

const field = (label: string) => screen.getByLabelText<HTMLInputElement>(label);
const shown = () => ({
  patient: field("Patient").value,
  fund: field("Fund").value,
  type: field("Procedure Type").value,
  date: field("Procedure Date").value,
  amount: field("Amount").value,
});

/** The user types in a search field, then clicks the choice it lists. */
async function pick(label: string, name: string) {
  await userEvent.clear(field(label));
  await userEvent.type(field(label), name);
  await userEvent.click(await screen.findByRole("option", { name }));
}
const choose = (name: string) => pick("Patient", name);
const chooseType = (id: string) => userEvent.selectOptions(field("Procedure Type"), id);
const enterDate = (display: string) =>
  fireEvent.change(field("Procedure Date"), { target: { value: display } });
async function enterAmount(typed: string) {
  await userEvent.clear(field("Amount"));
  if (typed) await userEvent.type(field("Amount"), typed);
}
const addAndContinue = () =>
  userEvent.click(screen.getByRole("button", { name: "Add and continue" }));
const addAndClose = () => userEvent.click(screen.getByRole("button", { name: "Add and close" }));

const refuse = (...reasons: ProcedureInvalidReason[]) =>
  vi.mocked(gateway.addProcedure).mockResolvedValueOnce({
    success: false,
    error: { code: "ProcedureInvalid", reasons },
  });

describe("AddProcedureModal — procedures one after the other (PRC)", () => {
  it("prc_s1 the procedures of the day before, one after the other", async () => {
    const { onAdded, onClose } = open();
    enterDate("27/12/2026");
    await choose("Claire");
    await addAndContinue();

    expect(await screen.findByRole("status")).toHaveTextContent(
      /Procedure added: Claire, Consultation of .*2026, .*45/,
    );
    expect(shown()).toEqual({
      patient: "",
      fund: "",
      type: "consultation",
      date: "27/12/2026",
      amount: "",
    });
    expect(field("Patient")).toHaveFocus();
    expect(onClose).not.toHaveBeenCalled();
    expect(mockToastShow).not.toHaveBeenCalled();

    await choose("Hugo");
    await addAndClose();

    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(onClose).toHaveBeenCalledWith(true);
    expect(onAdded).toHaveBeenCalledTimes(2);
    expect(vi.mocked(gateway.addProcedure).mock.calls).toEqual([
      ["claire", "f1", "consultation", "2026-12-27", 45000, "FUND", false],
      ["hugo", "f2", "bilan", "2026-12-27", 60000, "FUND", false],
    ]);
  });

  it("prc_s2 the window opened again proposes today and the last type", async () => {
    const { close } = open();
    enterDate("27/12/2026");
    await choose("Hugo");
    await addAndContinue();
    await screen.findByRole("status");
    close();

    open();

    expect(shown()).toMatchObject({ patient: "", type: "bilan", date: "28/12/2026" });
    expect(screen.queryByRole("status")).not.toBeInTheDocument();
  });

  it("prc_s3 the wrong patient is chosen first", async () => {
    open();
    await enterAmount("52,50");
    await choose("Ines");
    await choose("Emma");

    expect(shown()).toMatchObject({ fund: "931 (Caisse Nord)", type: "visite", amount: "52,50" });
  });

  it("prc_s4 the type is changed after the patient", async () => {
    open();
    await choose("Hugo");
    expect(shown()).toMatchObject({ type: "bilan", amount: "60,00" });

    await chooseType("consultation");

    expect(shown()).toMatchObject({ type: "consultation", amount: "45,00" });
  });

  it("prc_s5 a patient created from the window, with no procedure yet", async () => {
    localStorage.setItem("procedure-last-type", "bilan");
    const zoe = patient("Zoe");
    vi.mocked(gateway.createNewPatient).mockImplementation(async () => {
      useCacheStore.setState({ patients: [...PATIENTS, zoe] });
      return { success: true, data: zoe };
    });
    open();
    await userEvent.type(field("Patient"), "Zoe");
    await userEvent.click(await screen.findByRole("option", { name: "Create Patient" }));
    await userEvent.click(await screen.findByRole("button", { name: "Create Patient" }));

    await waitFor(() =>
      expect(shown()).toEqual({
        patient: "Zoe",
        fund: "",
        type: "bilan",
        date: "28/12/2026",
        amount: "60,00",
      }),
    );
    expect(field("Patient")).toHaveFocus();
  });

  it("snd_s1 the user types without looking at the screen", async () => {
    open();
    await choose("Claire");
    await addAndContinue();
    await screen.findByRole("status");
    expect(vi.mocked(soundService.play).mock.calls).toEqual([["saved"]]);

    refuse("PatientIdEmpty");
    await addAndContinue();

    expect(await screen.findByText("Choose a patient.")).toBeInTheDocument();
    expect(vi.mocked(soundService.play)).toHaveBeenLastCalledWith("refused");
  });

  it("prc_s6 a refusal in the middle of a series keeps everything", async () => {
    open();
    await choose("Claire");
    await addAndContinue();
    await screen.findByRole("status");
    await pick("Fund", "750 (Mutuelle)");
    await enterAmount("52,50");
    refuse("PatientIdEmpty");
    await addAndContinue();

    expect(await screen.findByText("Choose a patient.")).toBeInTheDocument();
    expect(shown()).toMatchObject({
      fund: "750 (Mutuelle)",
      type: "consultation",
      amount: "52,50",
    });
    // PRC-036 — what was added before is still said.
    expect(screen.getByRole("status")).toHaveTextContent("Claire");

    await choose("Lucie");
    await addAndContinue();

    await waitFor(() => expect(screen.getByRole("status")).toHaveTextContent("Lucie"));
    expect(gateway.addProcedure).toHaveBeenLastCalledWith(
      "lucie",
      "f2",
      "consultation",
      "2026-12-28",
      52500,
      "FUND",
      false,
    );
  });

  it("prc_s9 one patient pays by cheque", async () => {
    const { onClose } = open();
    await choose("Claire");
    await userEvent.click(screen.getByRole("button", { name: "Check" }));
    await addAndContinue();

    await waitFor(() => expect(screen.getByRole("status")).toHaveTextContent("Claire"));
    expect(screen.getByRole("button", { name: "Fund" })).toHaveAttribute("aria-pressed", "true");
    await choose("Hugo");
    await addAndClose();

    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(vi.mocked(gateway.addProcedure).mock.calls.map((call) => call[5])).toEqual([
      "CHECK",
      "FUND",
    ]);
  });

  it("prc_040 cash says that the payment is recorded with the procedure", async () => {
    const note =
      "Paid in cash on the procedure's date: the payment is recorded with the procedure.";
    open();
    await userEvent.click(screen.getByRole("button", { name: "Cash" }));
    expect(screen.queryByText(note)).not.toBeInTheDocument();

    await enterAmount("45");
    await userEvent.tab();

    expect(screen.getByText(note)).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Check" }));
    expect(screen.queryByText(note)).not.toBeInTheDocument();
  });

  it("prc_s7 a procedure is added with the keyboard alone", async () => {
    const { onClose } = open();
    expect(field("Patient")).toHaveFocus();
    await userEvent.keyboard("Hug");
    await screen.findByRole("option", { name: "Hugo" });
    await userEvent.keyboard("{Enter}");
    expect(field("Patient")).toHaveValue("Hugo");

    await userEvent.keyboard("{Enter}");
    // user-event presses no submit button placed out of its form, as Enter does in a browser:
    // the end-to-end test presses the key.
    fireEvent.submit(document.getElementById("procedure-form") as HTMLFormElement);

    await screen.findByRole("status");
    expect(gateway.addProcedure).toHaveBeenCalledTimes(1);
    expect(onClose).not.toHaveBeenCalled();
    expect(field("Patient")).toHaveFocus();
    expect(field("Patient")).toHaveValue("");
  });

  it("pro_s11 a patient known by a statement only", async () => {
    localStorage.setItem("procedure-last-type", "bilan");
    open();
    await choose("Lucie");

    expect(shown()).toMatchObject({ fund: "750 (Mutuelle)", type: "bilan", amount: "60,00" });
  });

  it("PRC-011 — Enter in the list of types adds the procedure", async () => {
    open();
    await choose("Hugo");
    field("Procedure Type").focus();

    await userEvent.keyboard("{Enter}");

    await screen.findByRole("status");
    expect(gateway.addProcedure).toHaveBeenCalledTimes(1);
  });

  it("PRC-012 — closes with no question, by the button and by the cross", async () => {
    const { onClose } = open();
    await enterAmount("52,50");

    for (const button of screen.getAllByRole("button", { name: "Close" })) {
      await userEvent.click(button);
    }

    expect(onClose.mock.calls).toEqual([[false], [false]]);
    expect(gateway.addProcedure).not.toHaveBeenCalled();
  });

  it("PRC-021 — a refused procedure does not change the type proposed next", async () => {
    localStorage.setItem("procedure-last-type", "bilan");
    const { close } = open();
    await chooseType("visite");
    refuse("PatientIdEmpty");
    await addAndContinue();
    await screen.findByText("Choose a patient.");
    close();

    open();

    expect(shown()).toMatchObject({ type: "bilan" });
  });

  it("sends one procedure when the button is pressed twice", async () => {
    let answer!: () => void;
    vi.mocked(gateway.addProcedure).mockReturnValue(
      new Promise((resolve) => {
        answer = () => resolve({ success: true, data: makeProcedure({ patient_id: "hugo" }) });
      }),
    );
    open();
    await choose("Hugo");
    await addAndContinue();
    fireEvent.submit(document.getElementById("procedure-form") as HTMLFormElement);

    expect(gateway.addProcedure).toHaveBeenCalledTimes(1);
    await act(async () => answer());
  });
});

describe("AddProcedureModal — a refusal", () => {
  it("PRO-120: an empty form is sent, and each refused field gets its own message", async () => {
    refuse("PatientIdEmpty", "ProcedureTypeIdEmpty", "ProcedureDateEmpty");
    const { onClose } = open();
    enterDate("");
    await addAndClose();

    expect(await screen.findByText("Choose a patient.")).toBeInTheDocument();
    expect(screen.getByText("Choose a procedure type.")).toBeInTheDocument();
    expect(screen.getByText("Enter the procedure date.")).toBeInTheDocument();
    // The fields say it all: no message of the window's repeats them.
    expect(mockToastShow).not.toHaveBeenCalled();
    expect(gateway.addProcedure).toHaveBeenCalledWith("", null, "", "", null, "FUND", false);
    expect(onClose).not.toHaveBeenCalled();
  });

  it("PRO-120: editing a refused field clears its message only", async () => {
    refuse("ProcedureTypeIdEmpty", "ProcedureDateInvalid");
    open();
    enterDate("31/02/2026");
    await addAndContinue();
    await screen.findByText("Choose a procedure type.");

    enterDate("28/12/2026");

    expect(screen.getByText("Choose a procedure type.")).toBeInTheDocument();
    expect(screen.queryByText("Enter a valid date.")).not.toBeInTheDocument();
  });

  it("#606 — a value a patient proposes clears the message under its field", async () => {
    refuse("PatientIdEmpty", "ProcedureTypeIdEmpty", "BilledAmountEmpty");
    open();
    await addAndContinue();
    await screen.findByText("Choose a procedure type.");

    await choose("Hugo");

    expect(screen.queryAllByRole("alert")).toEqual([]);
  });

  it("PRO-122: a new submit clears the earlier messages, another refusal puts none at a field", async () => {
    refuse("PatientIdEmpty");
    open();
    await addAndContinue();
    await screen.findByText("Choose a patient.");
    vi.mocked(gateway.addProcedure).mockResolvedValueOnce({
      success: false,
      error: { code: "PatientNotFound", patient_id: "p9" },
    });

    await addAndContinue();

    await waitFor(() => expect(mockToastShow).toHaveBeenCalledTimes(1));
    expect(screen.queryAllByRole("alert")).toEqual([]);
  });

  it("a call that fails keeps the window, frees the buttons and says it", async () => {
    vi.mocked(gateway.addProcedure).mockRejectedValueOnce(new Error("ipc"));
    const { onClose } = open();
    await choose("Hugo");
    await addAndClose();

    await waitFor(() => expect(mockToastShow).toHaveBeenCalledWith("error", expect.any(String)));
    expect(screen.getByRole("button", { name: "Add and close" })).toBeEnabled();
    expect(onClose).not.toHaveBeenCalled();
    expect(shown()).toMatchObject({ patient: "Hugo", amount: "60,00" });
  });
});

describe("AddProcedureModal — the amount", () => {
  it("num_s1 a third decimal is rounded: the field shows what is recorded", async () => {
    open();
    await choose("Claire");
    await enterAmount("42,505");
    await userEvent.tab();
    expect(shown().amount).toBe("42,51");

    await addAndContinue();

    expect(gateway.addProcedure).toHaveBeenCalledWith(
      "claire",
      "f1",
      "consultation",
      "2026-12-28",
      42510,
      "FUND",
      false,
    );
  });

  it.each(["12,50 €", "12abc", "1.234,50", "abc", ""])(
    "num_s2 the amount '%s' is refused at its field, never sent as another one",
    async (typed) => {
      refuse("BilledAmountEmpty");
      open();
      await choose("Claire");
      await enterAmount(typed);

      await addAndContinue();

      expect(await screen.findByText("Enter a valid amount.")).toBeInTheDocument();
      expect(vi.mocked(gateway.addProcedure).mock.calls[0]?.[4]).toBeNull();

      await enterAmount("12,50");
      expect(screen.queryByText("Enter a valid amount.")).not.toBeInTheDocument();
    },
  );

  it("NUM-013: a typed 0 is an amount", async () => {
    open();
    await enterAmount("0");
    await addAndContinue();

    expect(vi.mocked(gateway.addProcedure).mock.calls[0]?.[4]).toBe(0);
  });

  it.each([
    ["a type", () => chooseType("bilan")],
    ["a patient", () => choose("Hugo")],
  ])("NUM-012: an unreadable amount stays as typed when %s is chosen", async (_, chosen) => {
    open();
    await enterAmount("12,50 €");

    await chosen();

    expect(shown().amount).toBe("12,50 €");
  });

  it("an unreadable amount once deleted is filled in again by the type", async () => {
    open();
    await enterAmount("12,50 €");
    await enterAmount("");

    await chooseType("bilan");

    expect(shown().amount).toBe("60,00");
  });
});

describe("AddProcedureModal — its search fields", () => {
  /** The list a search opens: the types have options of their own. */
  const openList = async () => within(await screen.findByRole("listbox"));

  it("offers first the patient whose whole name is typed, one with an SSN before a namesake", async () => {
    const close = ["a", "b", "c", "d", "e", "f", "g"].map((end, i) => ({
      ...patient(`Dupont${end}`),
      ssn: `100000000000${i}`,
    }));
    useCacheStore.setState({
      patients: [
        ...close,
        { ...patient("Dupont"), id: "bare" },
        { ...patient("Dupont"), id: "full", ssn: "2000000000000" },
      ],
    });
    open();

    await userEvent.type(field("Patient"), "dupont");

    const offered = (await openList()).getAllByRole("option").map((option) => option.textContent);
    expect(offered.slice(0, 2)).toEqual(["Dupont (2000000000000)", "Dupont"]);
  });

  it("#1272 — says that no fund matches the text typed", async () => {
    open();
    await userEvent.type(field("Fund"), "Mutuelle Inconnue");

    expect(await screen.findByText("No fund matches “Mutuelle Inconnue”.")).toBeInTheDocument();
  });

  it.each(["750", "mutuelle"])(
    "#1272 — lists a fund by its identifier and its name, when %s is typed",
    async (typed) => {
      open();
      await userEvent.type(field("Fund"), typed);

      expect((await openList()).getByRole("option")).toHaveTextContent("750 (Mutuelle)");
    },
  );

  it("saves no fund once the fund is emptied (#1153)", async () => {
    open();
    await choose("Claire");
    await userEvent.clear(field("Fund"));
    await userEvent.click(field("Amount"));

    await addAndContinue();

    await screen.findByRole("status");
    expect(vi.mocked(gateway.addProcedure).mock.calls[0]?.[1]).toBeNull();
  });
});

describe("AddProcedureModal — a patient the backend refuses", () => {
  async function create(answer: Awaited<ReturnType<typeof gateway.createNewPatient>>) {
    vi.mocked(gateway.createNewPatient).mockResolvedValue(answer);
    open();
    await userEvent.type(field("Patient"), "Zoe");
    await userEvent.click(await screen.findByRole("option", { name: "Create Patient" }));
    await userEvent.click(await screen.findByRole("button", { name: "Create Patient" }));
    return within(document.getElementById("procedure-create-patient-dialog") as HTMLElement);
  }

  it.each([
    ["TODO-026: under the name, when it is empty", { code: "NameEmpty" }, /name/i],
    [
      "PAT-015: under the SSN, naming who holds it",
      { code: "SsnAlreadyUsed", patient_id: "hugo" },
      /Hugo/,
    ],
    ["TODO-026: in the form, when no field is named", { code: "DatabaseError" }, /error/i],
  ] as const)("%s", async (_, error, message) => {
    const form = await create({ success: false, error });

    expect(await form.findByRole("alert")).toHaveTextContent(message);
    expect(mockToastShow).not.toHaveBeenCalled();
    expect(field("Patient")).toHaveValue("");
  });
});

describe("AddProcedureModal — a patient maybe recorded already (PAT-021)", () => {
  const claire = {
    id: "claire",
    name: "Claire",
    ssn: null,
    procedure_count: 3,
    latest_procedure_date: "2026-12-01",
  };
  const form = () => document.getElementById("procedure-create-patient-dialog");
  const question = () => useRecordedPatientsStore.getState().question;
  // The application mounts the window that asks: here the test answers for the user.
  const answer = (
    given: Parameters<ReturnType<typeof useRecordedPatientsStore.getState>["answer"]>[0],
  ) => act(async () => useRecordedPatientsStore.getState().answer(given));

  async function createClare(ssn?: string) {
    vi.mocked(gateway.createNewPatient).mockResolvedValueOnce({
      success: false,
      error: { code: "PatientMaybeRecorded", patients: [claire] },
    });
    open();
    await userEvent.type(field("Patient"), "Clare");
    await userEvent.click(await screen.findByRole("option", { name: "Create Patient" }));
    if (ssn) await userEvent.type(document.getElementById("patient-ssn") as HTMLElement, ssn);
    await userEvent.click(await screen.findByRole("button", { name: "Create Patient" }));
    await waitFor(() => expect(question()).not.toBeNull());
    expect(question()).toMatchObject({ name: "Clare", patients: [claire], use: "choose" });
  }

  it("pat_s8 the recorded patient is chosen instead", async () => {
    vi.mocked(gateway.chooseRecordedPatient).mockResolvedValue({
      success: true,
      data: PATIENTS[0] as Patient,
    });
    await createClare("2850275123456");

    await answer({ kind: "use", patientId: "claire" });

    expect(gateway.chooseRecordedPatient).toHaveBeenCalledWith("claire", "2850275123456");
    expect(gateway.createNewPatient).toHaveBeenCalledOnce();
    expect(form()).toBeNull();
    expect(shown()).toMatchObject({ patient: "Claire", type: "consultation" });

    await addAndContinue();
    await screen.findByRole("status");
    expect(vi.mocked(gateway.addProcedure).mock.calls[0]?.[0]).toBe("claire");
  });

  it("pat_s10 a real namesake is created all the same", async () => {
    await createClare();
    vi.mocked(gateway.createNewPatient).mockResolvedValue({
      success: true,
      data: patient("Lucie"),
    });

    await answer({ kind: "create" });

    expect(gateway.createNewPatient).toHaveBeenLastCalledWith("Clare", null, true);
    expect(form()).toBeNull();
    expect(field("Patient")).toHaveValue("Lucie");
  });

  it("back to the entry: the form keeps the name, with the focus on it", async () => {
    await createClare();

    await answer({ kind: "back" });

    const name = document.getElementById("patient-name");
    expect(name).toHaveValue("Clare");
    expect(name).toHaveFocus();
    expect(gateway.createNewPatient).toHaveBeenCalledOnce();
  });
});

describe("AddProcedureModal — a second procedure on one day (PRO-350)", () => {
  const recorded = makeProcedure({
    id: "recorded",
    patient_id: "claire",
    fund_id: "f1",
    procedure_type_id: "consultation",
    procedure_date: "2026-12-28",
    billed_amount: 45000,
    payment_status: "CREATED",
  });
  const askAbout = (...procedures: Procedure[]) =>
    vi.mocked(gateway.addProcedure).mockResolvedValueOnce({
      success: false,
      error: { code: "DayAlreadyHasProcedure", recorded: procedures },
    });
  const question = () =>
    screen.queryByRole("dialog", { name: "This procedure may already be recorded" });
  const confirmed = () => vi.mocked(gateway.addProcedure).mock.calls.map((call) => call[6]);

  it("pro_s12 the same procedure typed twice", async () => {
    const { onAdded, onClose } = open();
    await choose("Claire");
    const typed = shown();
    askAbout(recorded);
    await addAndClose();

    expect(question()).toHaveTextContent(/A procedure of Claire is already recorded on .*2026/);
    expect(question()).toHaveTextContent(/Consultation, .*45.*Fund 931 · Caisse Nord.*Created/);
    expect(screen.getByRole("button", { name: "Back to the entry" })).toHaveFocus();
    expect(mockToastShow).not.toHaveBeenCalled();
    // SND-012 — typing in the fields, then a question: no sound.
    expect(soundService.play).not.toHaveBeenCalled();

    await userEvent.click(screen.getByRole("button", { name: "Back to the entry" }));

    expect(question()).toBeNull();
    expect(shown()).toEqual(typed);
    expect(field("Patient")).toHaveFocus();
    expect(confirmed()).toEqual([false]);
    expect(onAdded).not.toHaveBeenCalled();
    expect(onClose).not.toHaveBeenCalled();
  });

  it("pro_s13 two real procedures on one day, and the window waits for the next patient", async () => {
    const { onAdded, onClose } = open();
    await choose("Claire");
    askAbout(recorded, { ...recorded, id: "other", fund_id: null });
    await addAndContinue();
    expect(question()).toHaveTextContent(/2 procedures of Claire are already recorded/);
    expect(question()).toHaveTextContent(/No fund/);

    await userEvent.click(screen.getByRole("button", { name: "Add anyway" }));

    expect(await screen.findByRole("status")).toHaveTextContent(/Procedure added: Claire/);
    expect(question()).toBeNull();
    expect(confirmed()).toEqual([false, true]);
    expect(field("Patient")).toHaveValue("");
    expect(field("Patient")).toHaveFocus();
    expect(onAdded).toHaveBeenCalledTimes(1);
    expect(onClose).not.toHaveBeenCalled();
  });

  it("prc_s8 the window closed too soon waits for its question (PRC-013)", async () => {
    let answer!: () => void;
    vi.mocked(gateway.addProcedure).mockReturnValueOnce(
      new Promise((resolve) => {
        answer = () =>
          resolve({
            success: false,
            error: { code: "DayAlreadyHasProcedure", recorded: [recorded] },
          });
      }),
    );
    const { onClose } = open();
    await choose("Claire");
    await addAndContinue();

    fireEvent(screen.getByRole("dialog"), new Event("cancel", { cancelable: true }));
    for (const button of screen.getAllByRole("button", { name: "Close" })) {
      await userEvent.click(button);
    }
    await act(async () => answer());

    expect(onClose).not.toHaveBeenCalled();
    expect(question()).toBeInTheDocument();
  });

  it("closes the window once confirmed, when that is the button that was pressed", async () => {
    const { onClose } = open();
    await choose("Claire");
    askAbout(recorded);
    await addAndClose();

    await userEvent.click(screen.getByRole("button", { name: "Add anyway" }));

    await waitFor(() => expect(onClose).toHaveBeenCalledWith(true));
  });
});
