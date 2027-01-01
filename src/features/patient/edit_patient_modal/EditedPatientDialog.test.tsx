import { act, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { useCacheStore } from "@/infra/cache/store";
import { useEditedPatientStore } from "@/infra/patient/editedPatientStore";
import { makePatient } from "@/tests/patient.factory";
import * as gateway from "../gateway";
import { EditedPatientDialog } from "./EditedPatientDialog";

vi.mock("../gateway");

const lea = { ...makePatient({ id: "lea" }), name: "Lea Exemple", ssn: null };
const isOpen = () => screen.queryByRole("dialog") !== null;

describe("PRC-016 — the patient's window, asked by another screen", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useCacheStore.setState({ patients: [makePatient({ id: "other" }), lea] });
    render(<EditedPatientDialog />);
    act(() => useEditedPatientStore.getState().open("lea"));
  });

  it("saves the patient named, then closes", async () => {
    vi.mocked(gateway.updatePatient).mockResolvedValue({ success: true, data: lea });
    expect(screen.getByLabelText<HTMLInputElement>("Patient Name").value).toBe("Lea Exemple");

    await userEvent.type(screen.getByLabelText("Social Security Number"), "2000000000001");
    await userEvent.click(screen.getByRole("button", { name: "Update" }));

    expect(gateway.updatePatient).toHaveBeenCalledWith({ ...lea, ssn: "2000000000001" });
    expect(isOpen()).toBe(false);
  });

  it("keeps what is typed when the patients are read again meanwhile", async () => {
    const name = screen.getByLabelText<HTMLInputElement>("Patient Name");
    await userEvent.type(name, " Petit");
    act(() => useCacheStore.setState({ patients: [{ ...lea }] }));
    expect(name.value).toBe("Lea Exemple Petit");
  });

  it("closes on a cancel, nothing saved", async () => {
    await userEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(isOpen()).toBe(false);
    expect(gateway.updatePatient).not.toHaveBeenCalled();
  });
});
