import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Fund } from "@/bindings";
import { EditFundModal } from "./EditFundModal";

const { mockHandleSubmit } = vi.hoisted(() => ({
  mockHandleSubmit: vi.fn((e: Event) => {
    e.preventDefault();
  }),
}));

vi.mock("../shared/FundForm", () => ({
  FundForm: ({
    formData,
    handleChange,
  }: {
    formData: { fund_identifier: string; name: string };
    handleChange: (e: React.ChangeEvent<HTMLInputElement>) => void;
  }) => (
    <div>
      <input
        type="text"
        name="fund_identifier"
        value={formData.fund_identifier}
        onChange={handleChange}
        data-testid="form-identifier"
      />
      <input
        type="text"
        name="name"
        value={formData.name}
        onChange={handleChange}
        data-testid="form-name"
      />
    </div>
  ),
}));

vi.mock("./useEditFundModal", () => ({
  useEditFundModal: (fund: Fund | null) => {
    const [formData, setFormData] = useState({
      fund_identifier: fund?.fund_identifier || "",
      name: fund?.name || "",
    });

    const handleChange = (e: React.ChangeEvent<HTMLInputElement>) => {
      const { name, value } = e.target;
      setFormData((prev) => ({ ...prev, [name]: value }));
    };

    return {
      formData,
      errors: {},
      loading: false,
      handleChange,
      handleSubmit: mockHandleSubmit,
    };
  },
}));

describe("EditFundModal", () => {
  const mockFund: Fund = {
    id: "f1",
    fund_identifier: "CPAM-001",
    name: "CPAM",
    temp_id: null,
  };

  const mockOnClose = vi.fn();

  beforeEach(() => {
    vi.clearAllMocks();
  });

  it("renders dialog when isOpen is true and fund is present", () => {
    render(<EditFundModal fund={mockFund} isOpen={true} onClose={mockOnClose} />);

    expect(screen.getByRole("dialog")).toBeInTheDocument();
  });

  it("does not render when isOpen is false", () => {
    render(<EditFundModal fund={mockFund} isOpen={false} onClose={mockOnClose} />);

    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("does not render when fund is null", () => {
    render(<EditFundModal fund={null} isOpen={true} onClose={mockOnClose} />);

    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("populates form with fund data", () => {
    render(<EditFundModal fund={mockFund} isOpen={true} onClose={mockOnClose} />);

    expect(screen.getByDisplayValue("CPAM-001")).toBeInTheDocument();
    expect(screen.getByDisplayValue("CPAM")).toBeInTheDocument();
  });

  it("displays Cancel and Update buttons", () => {
    render(<EditFundModal fund={mockFund} isOpen={true} onClose={mockOnClose} />);

    expect(screen.getByRole("button", { name: "Cancel" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Update" })).toBeInTheDocument();
  });

  it("updates form data when user changes input", async () => {
    const user = userEvent.setup();

    render(<EditFundModal fund={mockFund} isOpen={true} onClose={mockOnClose} />);

    const identifierInput = screen.getByDisplayValue("CPAM-001") as HTMLInputElement;
    await user.clear(identifierInput);
    await user.type(identifierInput, "NEW-001");

    expect(identifierInput.value).toBe("NEW-001");
  });

  it("#808 — a click on Update submits the form", async () => {
    const user = userEvent.setup();

    render(<EditFundModal fund={mockFund} isOpen={true} onClose={mockOnClose} />);

    await user.click(screen.getByRole("button", { name: "Update" }));

    expect(mockHandleSubmit).toHaveBeenCalledTimes(1);
  });
});
