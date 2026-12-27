import { render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import "@/i18n/config";
import { useCacheStore } from "@/infra/cache/store";
import { makeFundPaymentGroup } from "@/tests/fund-payment.factory";
import { makePatient } from "@/tests/patient.factory";
import { makeProcedure } from "@/tests/procedure.factory";
import * as gateway from "../gateway";
import { EditFundPaymentModal } from "./EditFundPaymentModal";

vi.mock("../gateway");

describe("EditFundPaymentModal", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useCacheStore.setState({
      patients: [{ ...makePatient({ id: "pat-1" }), name: "Claire" }],
      funds: [],
    });
    vi.mocked(gateway.getFundPaymentGroupEditData).mockResolvedValue({
      success: true,
      data: {
        current_procedures: [makeProcedure({ id: "proc-1", patient_id: "pat-1" })],
        available_procedures: [],
      },
    });
    vi.mocked(gateway.getFundPaymentGroupTotalWith).mockResolvedValue({
      success: true,
      data: 412_300,
    });
  });

  it("FPM-S6: opened read only it says so and offers no update, opened to edit it offers one", async () => {
    const received = makeFundPaymentGroup({ status: "BANK_PAID", is_locked: true });
    const { rerender } = render(
      <EditFundPaymentModal isOpen payment={received} isReadOnly onClose={vi.fn()} />,
    );

    expect(await screen.findByText("Claire")).toBeInTheDocument();
    expect(screen.getByText("Locked — read only")).toBeInTheDocument();
    expect(await screen.findByText(/412[.,]30/)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Update" })).not.toBeInTheDocument();
    expect(screen.getByRole("checkbox")).toBeDisabled();

    rerender(<EditFundPaymentModal isOpen payment={makeFundPaymentGroup()} onClose={vi.fn()} />);

    expect(await screen.findByRole("button", { name: "Update" })).toBeEnabled();
    expect(screen.queryByText("Locked — read only")).not.toBeInTheDocument();
  });
});
