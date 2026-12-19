import { beforeEach, describe, expect, it, vi } from "vitest";
import type { BankEntry, BankEntryType } from "@/bindings";

vi.mock("@/bindings", () => ({
  commands: {
    deleteFundTransfer: vi.fn(),
    deleteDirectTransfer: vi.fn(),
    getFundGroupsTotal: vi.fn(),
    getProceduresTotal: vi.fn(),
  },
}));

vi.mock("@/infra/logger", () => ({
  logger: { info: vi.fn(), error: vi.fn(), debug: vi.fn(), warn: vi.fn() },
}));

import { commands } from "@/bindings";
import { deleteTransferByType, getFundGroupsTotal, getProceduresTotal } from "./gateway";

const deleteFund = vi.mocked(commands.deleteFundTransfer);
const deleteDirect = vi.mocked(commands.deleteDirectTransfer);

const entry = (transfer_type: BankEntryType): BankEntry => ({
  id: "entry-1",
  transfer_date: "2026-03-10",
  amount: 50_000,
  transfer_type,
  bank_account: { id: "acc-1", name: "Compte courant", iban: null },
});

describe("deleteTransferByType (R5)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    deleteFund.mockResolvedValue({ status: "ok", data: null });
    deleteDirect.mockResolvedValue({ status: "ok", data: null });
  });

  it.each<BankEntryType>(["FUND_WIRE", "FUND_OUTGOING_WIRE"])(
    "deletes a %s as a fund wire",
    async (type) => {
      await expect(deleteTransferByType(entry(type))).resolves.toEqual({
        success: true,
        data: undefined,
      });
      expect(deleteFund).toHaveBeenCalledWith("entry-1");
      expect(deleteDirect).not.toHaveBeenCalled();
    },
  );

  it.each<BankEntryType>(["PATIENT_CHECK", "PATIENT_CREDIT_CARD", "PATIENT_CASH"])(
    "deletes a %s as a direct payment",
    async (type) => {
      await expect(deleteTransferByType(entry(type))).resolves.toEqual({
        success: true,
        data: undefined,
      });
      expect(deleteDirect).toHaveBeenCalledWith("entry-1");
      expect(deleteFund).not.toHaveBeenCalled();
    },
  );

  // Each command's own refusal and failure paths.
  it.each([
    { type: "FUND_WIRE" as const, command: deleteFund },
    { type: "PATIENT_CASH" as const, command: deleteDirect },
  ])("returns the typed error of a refusal for a $type", async ({ type, command }) => {
    const error = { code: "TransferNotFound", bank_transfer_id: "entry-1" } as const;
    command.mockResolvedValue({ status: "error", error });

    await expect(deleteTransferByType(entry(type))).resolves.toEqual({ success: false, error });
  });

  it.each([
    { type: "FUND_WIRE" as const, command: deleteFund },
    { type: "PATIENT_CASH" as const, command: deleteDirect },
  ])(
    "answers a failed call for a $type with the infrastructure error",
    async ({ type, command }) => {
      command.mockRejectedValue(new Error("ipc down"));

      await expect(deleteTransferByType(entry(type))).resolves.toEqual({
        success: false,
        error: { code: "DatabaseError" },
      });
    },
  );
});

// BSM-072 — a selection's total, through the gateway's shared call.
describe("the selection's total", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it.each([
    { read: getFundGroupsTotal, command: vi.mocked(commands.getFundGroupsTotal) },
    { read: getProceduresTotal, command: vi.mocked(commands.getProceduresTotal) },
  ])(
    "answers the backend's total, its refusal, or the infrastructure error",
    async ({ read, command }) => {
      command.mockResolvedValueOnce({ status: "ok", data: 80_000 });
      await expect(read(["a", "b"])).resolves.toEqual({ success: true, data: 80_000 });
      expect(command).toHaveBeenCalledWith(["a", "b"]);

      command.mockResolvedValueOnce({ status: "error", error: { code: "DatabaseError" } });
      await expect(read(["a"])).resolves.toEqual({
        success: false,
        error: { code: "DatabaseError" },
      });

      command.mockRejectedValueOnce(new Error("ipc down"));
      await expect(read(["a"])).resolves.toEqual({
        success: false,
        error: { code: "DatabaseError" },
      });
    },
  );
});
