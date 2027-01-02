import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { useState } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { useCacheStore } from "@/infra/cache/store";
import { makeDirectPaymentCandidate } from "@/tests/bank.factory";
import * as directGateway from "../direct_payment/gateway";
import * as gateway from "../gateway";
import { SelectFundGroupsPanel } from "./SelectFundGroupsPanel";
import { SelectProceduresPanel } from "./SelectProceduresPanel";

vi.mock("../gateway");
vi.mock("../direct_payment/gateway");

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
    vi.mocked(directGateway.getEligibleProceduresForDirectPayment).mockImplementation(
      async (date) => ({
        success: true,
        data:
          date === "2026-03-10"
            ? [
                makeDirectPaymentCandidate({
                  procedure_id: "p1",
                  patient_id: "pat-1",
                  procedure_date: "2026-03-09",
                  billed_amount: 60000,
                }),
              ]
            : [],
      }),
    );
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

  // #1193
  it.each([
    ["fund payment", GroupsPanel, "1 ticked announced payment is"],
    ["procedure", ProceduresPanel, "1 ticked procedure is"],
  ])("a %s out of the days shown has a sentence that says so", async (_, Panel, subject) => {
    const { rerender } = render(<Panel transferDate="2026-03-10" />);
    fireEvent.click(await screen.findByRole("checkbox"));
    expect(document.querySelector("[id$='-kept-notice']")).toBeNull();

    rerender(<Panel transferDate="2026-06-25" />);

    expect(await screen.findByText(new RegExp(`^${subject} not within the 7 days`))).toBeVisible();
  });
});

describe("a ticked item the typed text leaves out (#1193)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useCacheStore.setState({
      funds: [
        { id: "f1", fund_identifier: "931", name: "Fund One", temp_id: null },
        { id: "f2", fund_identifier: "932", name: "Fund Two", temp_id: null },
      ],
    });
    vi.mocked(gateway.getAllUnsettledFundGroups).mockResolvedValue({
      success: true,
      data: [
        { group_id: "g1", fund_id: "f1", payment_date: "2026-03-08", total_amount: 150000 },
        { group_id: "g2", fund_id: "f2", payment_date: "2026-03-07", total_amount: 90000 },
      ],
    });
    vi.mocked(directGateway.getAllEligibleProceduresForDirectPayment).mockResolvedValue({
      success: true,
      data: [
        makeDirectPaymentCandidate({
          procedure_id: "p1",
          patient_id: "pat-1",
          procedure_date: "2026-03-09",
          billed_amount: 60000,
        }),
        makeDirectPaymentCandidate({
          procedure_id: "p2",
          patient_id: "pat-2",
          procedure_date: "2026-02-01",
          billed_amount: 40000,
        }),
      ],
    });
  });

  it.each([
    ["fund payment", GroupsPanel, "two", "ticked announced payment", /Fund One/, /Fund Two/],
    ["procedure", ProceduresPanel, "2026-02", "ticked procedure", /pat-1/, /pat-2/],
  ])(
    "a %s stays above the list, ticked, with a sentence that counts it",
    async (_, Panel, typed, noun, first, second) => {
      const box = (name: RegExp) => screen.getByRole("checkbox", { name });
      render(<Panel transferDate="" />);
      fireEvent.click(screen.getByRole("button", { name: "Expand search" }));
      fireEvent.click(await screen.findByRole("checkbox", { name: first }));

      fireEvent.change(screen.getByRole("textbox"), { target: { value: typed } });

      expect(box(first)).toBeChecked();
      expect(box(second)).not.toBeChecked();
      expect(screen.getByText(`1 ${noun} does not match the search`)).toBeVisible();

      fireEvent.click(box(second));
      fireEvent.change(screen.getByRole("textbox"), { target: { value: "nothing like it" } });
      expect(screen.getByText(`2 ${noun}s do not match the search`)).toBeVisible();

      fireEvent.click(box(first));
      fireEvent.click(box(second));
      expect(screen.queryByRole("checkbox")).toBeNull();
      expect(screen.queryByText(/match the search/)).toBeNull();
    },
  );
});
