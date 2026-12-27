import { renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, onTestFinished, vi } from "vitest";
import i18n from "@/i18n/config";
import { makeBankAccount, makeBankEntry } from "@/tests/bank.factory";
import { useBankTransferStore } from "./store";
import { useBankEntryManager } from "./useBankEntryManager";

const getFundWires = vi.fn();
vi.mock("./gateway", () => ({ getFundWires: () => getFundWires() }));

const account = makeBankAccount({ id: "acc-1", name: "Compte courant" });

describe("useBankEntryManager (#642)", () => {
  beforeEach(() => {
    const wire = makeBankEntry({
      id: "wire",
      transfer_type: "FUND_WIRE",
      amount: 124050,
      bank_account: account,
    });
    // BSM-060 — the fund page lists the wires the backend reads with their groups.
    getFundWires.mockResolvedValue({ success: true, data: [{ wire, settled_group_count: 1 }] });
    // #656 — the direct page lists the payments the backend reads, as they come.
    useBankTransferStore.setState({
      transfers: [
        makeBankEntry({ id: "check", transfer_type: "PATIENT_CHECK", amount: 60000 }),
        makeBankEntry({ id: "cash", transfer_type: "PATIENT_CASH", amount: 25000 }),
      ],
      loading: false,
      error: null,
    });
  });

  it("lists on each page what the backend reads for it", async () => {
    const direct = renderHook(() => useBankEntryManager("direct", "")).result.current;
    const fund = renderHook(() => useBankEntryManager("fund", "")).result;

    expect(direct.entries.map((e) => e.id)).toEqual(["check", "cash"]);
    expect(direct.count).toBe(2);
    await waitFor(() => expect(fund.current.entries.map((e) => e.id)).toEqual(["wire"]));
  });

  it.each(["1 234,50", "1234,50", "1234,50 €"])(
    "finds an entry by its amount typed %j",
    async (typed) => {
      await i18n.changeLanguage("fr");
      onTestFinished(async () => void (await i18n.changeLanguage("en")));
      useBankTransferStore.setState({
        transfers: [
          makeBankEntry({ id: "wanted", transfer_type: "PATIENT_CHECK", amount: 1234500 }),
          makeBankEntry({ id: "other", transfer_type: "PATIENT_CHECK", amount: 234500 }),
        ],
      });

      const { result } = renderHook(() => useBankEntryManager("direct", typed));

      expect(result.current.entries.map((e) => e.id)).toEqual(["wanted"]);
    },
  );

  it("searches a direct payment by its method", () => {
    const { result } = renderHook(() => useBankEntryManager("direct", "cash"));

    expect(result.current.entries.map((e) => e.id)).toEqual(["cash"]);
    expect(result.current.count).toBe(1);
  });

  it("searches a fund wire by its account, whatever the case", async () => {
    const found = renderHook(() => useBankEntryManager("fund", "COMPTE")).result;
    const none = renderHook(() => useBankEntryManager("fund", "livret")).result;

    await waitFor(() => expect(found.current.entries).toHaveLength(1));
    expect(none.current.entries).toEqual([]);
  });
});
