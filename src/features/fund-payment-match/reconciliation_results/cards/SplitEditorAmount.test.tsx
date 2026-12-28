import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it, vi } from "vitest";
import type { NormalizedPdfLine } from "@/bindings";
import "@/i18n/config";
import { soundService } from "@/ui/sound/soundService";
import * as gateway from "../../gateway";
import { SplitEditor } from "./SplitEditor";

vi.mock("../../gateway", () => ({ checkSplitIntoProcedures: vi.fn() }));

const line: NormalizedPdfLine = {
  line_index: 3,
  payment_date: "2026-01-20",
  invoice_number: "INV-3",
  fund_name: "CPAM 75",
  patient_name: "DOE JANE",
  ssn: "1234567890123",
  nature: "SF",
  procedure_start_date: "2026-01-10",
  procedure_end_date: "2026-01-14",
  is_period: true,
  amount: 60000,
};

// The editor with its real hook and field: SplitEditor.test.tsx replaces the hook.
it("NUM-015: an amount that cannot be read is sent as missing, and refused at its field", async () => {
  vi.mocked(gateway.checkSplitIntoProcedures).mockResolvedValue({
    success: false,
    error: { code: "SplitInvalid", reasons: [], parts: [["AmountEmpty"]] },
  });
  const onAccept = vi.fn();
  const user = userEvent.setup();
  render(<SplitEditor line={line} onAccept={onAccept} onCancel={vi.fn()} />);

  const amount = document.getElementById("fund-payment-match-split-3-amount-0") as HTMLInputElement;
  await user.click(amount);
  await user.paste("12abc");
  await user.click(
    document.getElementById("fund-payment-match-split-3-validate") as HTMLButtonElement,
  );

  expect(gateway.checkSplitIntoProcedures).toHaveBeenCalledWith(line, [
    { procedure_date: "2026-01-10", billed_amount: null },
  ]);
  expect(await screen.findByRole("alert")).toHaveTextContent("Enter the amount.");
  expect(amount).toHaveValue("12abc");
  expect(onAccept).not.toHaveBeenCalled();
  expect(soundService.play).toHaveBeenCalledWith("refused");
});
