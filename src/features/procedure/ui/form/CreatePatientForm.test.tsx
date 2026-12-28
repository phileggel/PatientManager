import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { soundService } from "@/ui/sound/soundService";
import { CreatePatientForm } from "./CreatePatientForm";

describe("CreatePatientForm (#387)", () => {
  it("shows in words the keys its submit answers, under each field and for the form", async () => {
    const onSubmit = vi.fn().mockResolvedValue({
      name: { key: "procedure:form_errors.patient_name_missing" },
      ssn: { key: "patient:errors.ssn_already_used", params: { name: "Claire Martin" } },
      submit: { key: "patient:errors.database_error" },
    });
    render(<CreatePatientForm isOpen onClose={vi.fn()} onSubmit={onSubmit} />);

    await userEvent.click(
      document.getElementById("procedure-create-patient-submit") as HTMLElement,
    );

    expect(await screen.findByText("Enter the patient's name.")).toBeInTheDocument();
    // PAT-015
    expect(screen.getByText("SSN already used by Claire Martin")).toBeInTheDocument();
    expect(document.getElementById("create-patient-error")).toHaveTextContent(
      "An unexpected database error occurred",
    );
    expect(soundService.play).toHaveBeenCalledWith("refused");
  });
});
