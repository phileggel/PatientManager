import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import * as procedureTypeGateway from "@/features/procedure-type/gateway";
import { makeProcedureType } from "@/tests/procedure.factory";
import { soundService } from "@/ui/sound/soundService";
import { CreateProcedureTypeModal } from "./CreateProcedureTypeModal";

vi.mock("@/features/procedure-type/gateway");

const created = makeProcedureType({ id: "pt-1", name: "Long consultation" });
const onSuccess = vi.fn();
const amountField = () => document.getElementById("type-amount") as HTMLInputElement;

async function openAndName(user: ReturnType<typeof userEvent.setup>) {
  render(
    <CreateProcedureTypeModal isOpen defaultAmount={50} onClose={vi.fn()} onSuccess={onSuccess} />,
  );
  await user.type(document.getElementById("type-name") as HTMLInputElement, "Long consultation");
  await user.clear(amountField());
}
const create = () =>
  document.getElementById("excel-create-procedure-type-create") as HTMLButtonElement;

describe("CreateProcedureTypeModal — a type created during an import", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.mocked(procedureTypeGateway.addProcedureType).mockResolvedValue({
      success: true,
      data: created,
    });
  });

  it.each(["12abc", ""])("num_s5 the amount '%s' is refused, no type is created", async (typed) => {
    const user = userEvent.setup();
    await openAndName(user);
    if (typed) await user.type(amountField(), typed);
    await user.click(create());

    expect(await screen.findByText("Enter a valid amount.")).toBeInTheDocument();
    expect(procedureTypeGateway.addProcedureType).not.toHaveBeenCalled();
    expect(onSuccess).not.toHaveBeenCalled();
    expect(soundService.play).toHaveBeenCalledWith("refused");

    await user.type(amountField(), "1");
    expect(screen.queryByText("Enter a valid amount.")).not.toBeInTheDocument();
  });

  it("NUM-012: the field keeps what is typed, and a corrected amount is recorded", async () => {
    const user = userEvent.setup();
    await openAndName(user);
    expect(amountField()).toHaveValue("");
    await user.type(amountField(), "12a");
    expect(amountField()).toHaveValue("12a");

    await user.type(amountField(), "{Backspace},5");
    await user.click(create());

    await waitFor(() =>
      expect(procedureTypeGateway.addProcedureType).toHaveBeenCalledWith(
        "Long consultation",
        12500,
        undefined,
      ),
    );
  });

  it("NUM-013: a negative amount's refusal is under the field", async () => {
    const user = userEvent.setup();
    vi.mocked(procedureTypeGateway.addProcedureType).mockResolvedValue({
      success: false,
      error: { code: "DefaultAmountNegative" },
    });
    await openAndName(user);
    await user.type(amountField(), "-5");
    await user.click(create());

    expect(await screen.findByText("Default amount cannot be negative")).toBeInTheDocument();
    expect(document.getElementById("create-type-error")).toBeNull();
    expect(soundService.play).toHaveBeenCalledWith("refused");
  });

  it("ticket #1062: a call that throws shows a translated message, not its own text", async () => {
    const user = userEvent.setup();
    vi.mocked(procedureTypeGateway.addProcedureType).mockRejectedValue(new Error("ipc down"));
    await openAndName(user);
    await user.type(amountField(), "5");
    await user.click(create());

    expect(await screen.findByText("An unexpected error occurred.")).toBeInTheDocument();
    expect(screen.queryByText(/ipc down/)).not.toBeInTheDocument();
    expect(soundService.play).toHaveBeenCalledWith("refused");
  });
});
