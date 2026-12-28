import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { makeProcedureType } from "@/tests/procedure.factory";
import { toastService } from "@/ui/components/snackbar";
import { soundService } from "@/ui/sound/soundService";
import { CreateProcedureTypeModal } from "../create_procedure_type_modal/CreateProcedureTypeModal";
import { EditProcedureTypeModal } from "../edit_procedure_type_modal/EditProcedureTypeModal";
import { addProcedureType, updateProcedureType } from "../gateway";

vi.mock("../gateway", () => ({ addProcedureType: vi.fn(), updateProcedureType: vi.fn() }));

const recorded = makeProcedureType({ id: "pt-1", name: "Consultation", default_amount: 42505 });
const amountOf = (window: string) =>
  document.getElementById(`${window}-procedure-type-defaultAmount`) as HTMLInputElement;

describe("the amount of a procedure type, typed in its window", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.mocked(addProcedureType).mockResolvedValue({ success: true, data: recorded });
    vi.mocked(updateProcedureType).mockResolvedValue({ success: true, data: recorded });
  });

  it("NUM-010, NUM-011: a third decimal is shown and recorded rounded to the cent", async () => {
    const user = userEvent.setup();
    render(<CreateProcedureTypeModal isOpen onClose={vi.fn()} />);
    await user.type(
      document.getElementById("create-procedure-type-name") as HTMLInputElement,
      "Bilan",
    );
    await user.type(amountOf("create"), "1 042,505");
    await user.tab();
    expect(amountOf("create").value.replace(/\s/g, " ")).toBe("1 042,51");

    await user.click(screen.getByRole("button", { name: "Add Procedure Type" }));
    await waitFor(() => expect(addProcedureType).toHaveBeenCalledWith("Bilan", 1042510, ""));
  });

  it("NUM-010: an edit that leaves the amount alone sends it as it was recorded", async () => {
    const user = userEvent.setup();
    render(<EditProcedureTypeModal procedureType={recorded} isOpen onClose={vi.fn()} />);
    await user.click(amountOf("edit"));
    await user.tab();
    expect(amountOf("edit").checkValidity()).toBe(true);

    await user.click(screen.getByRole("button", { name: "Update" }));
    await waitFor(() =>
      expect(updateProcedureType).toHaveBeenCalledWith(
        expect.objectContaining({ default_amount: 42505 }),
      ),
    );
  });

  it.each(["", "12abc"])("R8: '%s' is refused under the field", async (typed) => {
    const user = userEvent.setup();
    render(<EditProcedureTypeModal procedureType={recorded} isOpen onClose={vi.fn()} />);
    await user.clear(amountOf("edit"));
    if (typed) await user.type(amountOf("edit"), typed);
    await user.click(screen.getByRole("button", { name: "Update" }));
    expect(await screen.findByText("Enter a valid amount.")).toBeInTheDocument();
    expect(updateProcedureType).not.toHaveBeenCalled();
  });

  it.each(["", "12abc"])("NUM-013: '%s' is refused under the field on creating", async (typed) => {
    const user = userEvent.setup();
    render(<CreateProcedureTypeModal isOpen onClose={vi.fn()} />);
    const add = screen.getByRole("button", { name: "Add Procedure Type" });
    expect(add).toBeDisabled();
    await user.type(
      document.getElementById("create-procedure-type-name") as HTMLInputElement,
      "Bilan",
    );
    if (typed) await user.type(amountOf("create"), typed);
    await user.click(add);

    expect(await screen.findByText("Enter a valid amount.")).toBeInTheDocument();
    expect(amountOf("create")).toHaveAttribute("aria-required", "true");
    expect(addProcedureType).not.toHaveBeenCalled();
  });

  it.each(["create", "edit"])(
    "R2: a negative amount is refused under the field, %s",
    async (window) => {
      const user = userEvent.setup();
      const refused = { success: false, error: { code: "DefaultAmountNegative" } } as const;
      vi.mocked(addProcedureType).mockResolvedValue(refused);
      vi.mocked(updateProcedureType).mockResolvedValue(refused);
      render(
        window === "create" ? (
          <CreateProcedureTypeModal isOpen onClose={vi.fn()} />
        ) : (
          <EditProcedureTypeModal procedureType={recorded} isOpen onClose={vi.fn()} />
        ),
      );
      const name = document.getElementById(`${window}-procedure-type-name`) as HTMLInputElement;
      await user.clear(name);
      await user.type(name, "Bilan");
      await user.clear(amountOf(window));
      await user.type(amountOf(window), "-5");
      await user.click(document.getElementById(`${window}-procedure-type-submit`) as HTMLElement);

      expect(await screen.findByRole("alert")).toHaveTextContent(
        "Default amount cannot be negative",
      );
      expect(soundService.play).toHaveBeenCalledWith("refused");
      expect(toastService.show).not.toHaveBeenCalled();
    },
  );
});
