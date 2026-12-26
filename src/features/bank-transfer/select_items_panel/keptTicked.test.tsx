import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { useState } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import * as gateway from "../gateway";
import { SelectFundGroupsPanel } from "./SelectFundGroupsPanel";
import { SelectProceduresPanel } from "./SelectProceduresPanel";

vi.mock("../gateway");

function GroupsPanel({ transferDate }: { transferDate: string }) {
  const [ids, setIds] = useState<string[]>([]);
  return (
    <SelectFundGroupsPanel
      transferDate={transferDate}
      selectedGroupIds={ids}
      onSelectionChange={setIds}
    />
  );
}

function ProceduresPanel({ transferDate }: { transferDate: string }) {
  const [ids, setIds] = useState<string[]>([]);
  return (
    <SelectProceduresPanel
      transferDate={transferDate}
      selectedProcedureIds={ids}
      onSelectionChange={setIds}
    />
  );
}

describe("a ticked item once the date has changed (#1163)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.mocked(gateway.getUnsettledFundGroups).mockImplementation(async (date) => ({
      success: true,
      data:
        date === "2026-03-10"
          ? [{ group_id: "g1", fund_id: "f1", payment_date: "2026-03-08", total_amount: 150000 }]
          : [],
    }));
    vi.mocked(gateway.getEligibleProceduresForDirectPayment).mockImplementation(async (date) => ({
      success: true,
      data:
        date === "2026-03-10"
          ? [
              {
                procedure_id: "p1",
                patient_id: "pat-1",
                procedure_date: "2026-03-09",
                billed_amount: 60000,
              },
            ]
          : [],
    }));
  });

  it.each([
    ["fund payment", GroupsPanel],
    ["procedure", ProceduresPanel],
  ])("a %s stays visible and ticked until it is unticked", async (_, Panel) => {
    const { rerender } = render(<Panel transferDate="2026-03-10" />);
    fireEvent.click(await screen.findByRole("checkbox"));

    rerender(<Panel transferDate="2026-06-25" />);
    await screen.findByText(/within 7 days/i);
    expect(screen.getByRole("checkbox")).toBeChecked();

    rerender(<Panel transferDate="2026-03-10" />);
    await waitFor(() => expect(document.querySelector("[id$='-kept-list']")).toBeNull());
    expect(screen.getByRole("checkbox")).toBeChecked();

    rerender(<Panel transferDate="2026-06-25" />);
    await screen.findByText(/within 7 days/i);
    fireEvent.click(screen.getByRole("checkbox"));
    expect(screen.queryByRole("checkbox")).toBeNull();
  });
});
