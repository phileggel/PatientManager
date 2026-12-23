import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { CreatePatientForm } from "./CreatePatientForm";

describe("CreatePatientForm (#387)", () => {
  it("shows in words the keys its submit answers, under the name and for the form", async () => {
    const onSubmit = vi.fn().mockResolvedValue({
      name: "procedure:form_errors.patient_name_missing",
      submit: "patient:errors.database_error",
    });
    render(<CreatePatientForm isOpen onClose={vi.fn()} onSubmit={onSubmit} />);

    await userEvent.click(
      document.getElementById("procedure-create-patient-submit") as HTMLElement,
    );

    expect(await screen.findByText("Enter the patient's name.")).toBeInTheDocument();
    expect(document.getElementById("create-patient-error")).toHaveTextContent(
      "An unexpected database error occurred",
    );
  });
});
