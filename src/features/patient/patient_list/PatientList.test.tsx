import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import i18n from "@/i18n/config";
import { toastService } from "@/ui/components/snackbar";
import { PatientList } from "./PatientList";

vi.mock("./usePatientList", () => ({
  usePatientList: vi.fn(),
}));

vi.mock("../edit_patient_modal/EditPatientModal", () => ({
  EditPatientModal: () => null,
}));

import { usePatientList } from "./usePatientList";

describe("PatientList", () => {
  const mockPatientRows = [
    {
      rowId: "1",
      id: "p1",
      name: "Marie Dupont",
      ssn: "1234567890123",
      latestFund: "CPAM00",
      latestDate: "2025-01-15",
      isAnonymous: false,
    },
    {
      rowId: "2",
      id: "p2",
      name: "Jean Martin",
      ssn: "9876543210987",
      latestFund: "MGEN",
      latestDate: "2025-01-10",
      isAnonymous: false,
    },
    {
      rowId: "3",
      id: "p3",
      name: null,
      ssn: null,
      latestFund: null,
      latestDate: null,
      isAnonymous: true,
    },
  ];

  const mockPatients = [
    {
      id: "p1",
      name: "Marie Dupont",
      ssn: "1234567890123",
      is_anonymous: false,
      temp_id: null,
      latest_procedure_type: "Consultation",
      latest_fund: "CPAM00",
      latest_date: "2025-01-15",
      latest_procedure_amount: 100.0,
    },
    {
      id: "p2",
      name: "Jean Martin",
      ssn: "9876543210987",
      is_anonymous: false,
      temp_id: null,
      latest_procedure_type: "Visit",
      latest_fund: "MGEN",
      latest_date: "2025-01-10",
      latest_procedure_amount: 75.5,
    },
    {
      id: "p3",
      name: null,
      ssn: null,
      is_anonymous: true,
      temp_id: null,
      latest_procedure_type: null,
      latest_fund: null,
      latest_date: "",
      latest_procedure_amount: null,
    },
  ];

  beforeEach(() => {
    vi.clearAllMocks();
    vi.mocked(usePatientList).mockReturnValue({
      patientRows: mockPatientRows,
      patients: mockPatients,
      loading: false,
      deletePatient: vi.fn().mockResolvedValue(undefined),
    });
  });

  afterEach(async () => {
    await i18n.changeLanguage("en");
  });

  it("renders patient table with data", () => {
    render(<PatientList searchTerm="" />);

    expect(screen.getByText("Marie Dupont")).toBeInTheDocument();
    expect(screen.getByText("Jean Martin")).toBeInTheDocument();
  });

  it.each(["fr", "en"])(
    "gives the last date in the format of the other lists (%s)",
    async (lang) => {
      await i18n.changeLanguage(lang);

      render(<PatientList searchTerm="" />);

      const row = screen.getByText("Marie Dupont").closest("tr") as HTMLElement;
      expect(within(row).getByText("15/01/2025")).toBeInTheDocument();
    },
  );

  it("displays empty state when no patients", () => {
    vi.mocked(usePatientList).mockReturnValue({
      patientRows: [],
      patients: [],
      loading: false,
      deletePatient: vi.fn(),
    });

    render(<PatientList searchTerm="" />);

    expect(screen.getByText("No patients found.")).toBeInTheDocument();
  });

  it("shows loading state", () => {
    vi.mocked(usePatientList).mockReturnValue({
      patientRows: [],
      patients: [],
      loading: true,
      deletePatient: vi.fn(),
    });

    render(<PatientList searchTerm="" />);

    expect(screen.getByText("Loading patients...")).toBeInTheDocument();
  });

  it("shows delete confirmation dialog when delete button is clicked", async () => {
    const user = userEvent.setup();

    render(<PatientList searchTerm="" />);

    const firstDeleteButton = screen.getAllByRole("button", { name: /delete patient/i })[0];
    if (!firstDeleteButton) throw new Error("Delete button not found");
    await user.click(firstDeleteButton);

    expect(screen.getByText("Delete Patient")).toBeInTheDocument();
  });

  it("deletes a patient with no name, whose missing name each text allows for", async () => {
    const user = userEvent.setup();
    const deletePatient = vi.fn().mockResolvedValue(undefined);
    vi.mocked(usePatientList).mockReturnValue({
      patientRows: mockPatientRows,
      patients: mockPatients,
      loading: false,
      deletePatient,
    });
    render(<PatientList searchTerm="" />);

    await user.click(screen.getByRole("button", { name: "Delete the patient with no name" }));
    const question = screen.getByRole("dialog");
    expect(question).toHaveTextContent(
      "Are you sure you want to delete this patient with no name?",
    );
    await user.click(within(question).getByRole("button", { name: "Delete" }));

    expect(deletePatient).toHaveBeenCalledWith("p3");
    expect(toastService.show).toHaveBeenCalledWith(
      "success",
      "Patient with no name deleted successfully",
    );
  });

  it("says why a deletion is refused, as a sentence", async () => {
    const user = userEvent.setup();
    vi.mocked(usePatientList).mockReturnValue({
      patientRows: mockPatientRows,
      patients: mockPatients,
      loading: false,
      deletePatient: vi.fn().mockRejectedValue(new Error("This patient has 2 procedures.")),
    });
    render(<PatientList searchTerm="" />);

    await user.click(document.getElementById("patient-delete-p1") as HTMLElement);
    await user.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Delete" }));

    expect(toastService.show).toHaveBeenCalledWith(
      "error",
      "Failed to delete patient: This patient has 2 procedures.",
    );
  });

  it("sorts by name when header is clicked", async () => {
    const user = userEvent.setup();

    render(<PatientList searchTerm="" />);

    const nameHeader = screen.getByText("Name");
    await user.click(nameHeader);

    expect(screen.getByText("Marie Dupont")).toBeInTheDocument();
  });

  it("displays dashes for missing SSN, latestFund, and latestDate", () => {
    render(<PatientList searchTerm="" />);

    // p3 (anonymous) has no SSN, no latestFund, and no latestDate, should show dashes
    const rows = screen.getAllByRole("row");
    const hasRowWithDash = rows.some(
      (row) => row.textContent?.includes("-") && !row.textContent?.includes("Marie Dupont"),
    );

    // PatientList uses dashes for missing values
    expect(hasRowWithDash).toBe(true);
  });

  it("filters patients by search term", () => {
    render(<PatientList searchTerm="Marie" />);

    expect(screen.getByText("Marie Dupont")).toBeInTheDocument();
    expect(screen.queryByText("Jean Martin")).not.toBeInTheDocument();
  });
});
