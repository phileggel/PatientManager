import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { PatientSummary } from "@/bindings";
import { useCacheStore } from "@/infra/cache/store";
import { makePatient } from "@/tests/patient.factory";
import { AddPatientPanel } from "../add_patient_panel/AddPatientPanel";
import * as gateway from "../gateway";
import { RecordedPatientsDialog } from "./RecordedPatientsDialog";

vi.mock("../gateway");

const RECORDED: PatientSummary = {
  id: "hugo",
  name: "Hugo Petit",
  ssn: null,
  procedure_count: 2,
  latest_procedure_date: "2026-12-01",
};
const question = () =>
  screen.queryByRole("dialog", { name: "This patient may already be recorded" });
const nameField = () => screen.getByLabelText<HTMLInputElement>("Patient Name");

/** The patients page and the window the application mounts, the first answer being the question. */
async function add(name: string, ...patients: PatientSummary[]) {
  vi.mocked(gateway.addPatient).mockResolvedValueOnce({
    success: false,
    error: { code: "PatientMaybeRecorded", patients },
  });
  render(
    <>
      <AddPatientPanel />
      <RecordedPatientsDialog />
    </>,
  );
  await userEvent.type(nameField(), name);
  await userEvent.click(screen.getByRole("button", { name: "Add Patient" }));
  await waitFor(() => expect(question()).not.toBeNull());
}

beforeEach(() => {
  vi.clearAllMocks();
  const hugo = { ...makePatient({ id: "hugo" }), name: "Hugo Petit", ssn: null };
  useCacheStore.setState({ patients: [hugo] });
});

describe("RecordedPatientsDialog", () => {
  it("pat_s9 first and last names swapped: the recorded patient opens, none is added", async () => {
    await add("Petit Hugo", RECORDED);
    expect(question()).toHaveTextContent(/You are creating “Petit Hugo”\. This record/);
    expect(question()).toHaveTextContent(/Hugo Petit.*2 procedures · last on/);
    expect(screen.getByRole("button", { name: "Back to the entry" })).toHaveFocus();

    await userEvent.click(screen.getByRole("button", { name: "See this record" }));

    expect(question()).toBeNull();
    expect(document.getElementById("edit-patient-modal")).toBeInTheDocument();
    expect(gateway.addPatient).toHaveBeenCalledOnce();
  });

  it("pat_s10 a real namesake is added all the same", async () => {
    await add("Hugo Petit", RECORDED);
    vi.mocked(gateway.addPatient).mockResolvedValue({ success: true, data: makePatient() });

    await userEvent.click(screen.getByRole("button", { name: "Create anyway" }));

    expect(gateway.addPatient).toHaveBeenLastCalledWith("Hugo Petit", "", true);
    await waitFor(() => expect(nameField()).toHaveValue(""));
  });

  it("back to the entry keeps what was typed, with the focus on the name", async () => {
    const unknown = { ...RECORDED, id: "h2", procedure_count: 0, latest_procedure_date: null };
    await add("Hugo Petit", RECORDED, unknown);
    expect(question()).toHaveTextContent(/These records/);
    expect(question()).toHaveTextContent(/No procedure/);

    await userEvent.click(screen.getByRole("button", { name: "Back to the entry" }));

    expect(question()).toBeNull();
    expect(nameField()).toHaveValue("Hugo Petit");
    expect(nameField()).toHaveFocus();
    expect(gateway.addPatient).toHaveBeenCalledOnce();
  });
});
