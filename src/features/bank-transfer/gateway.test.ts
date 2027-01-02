import { beforeEach, describe, expect, it, vi } from "vitest";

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
import { deleteDirectTransfer, getProceduresTotal } from "./direct_payment/gateway";
import { deleteFundTransfer, getFundGroupsTotal } from "./gateway";

describe("the deletion of an entry (R5)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  const DELETIONS = [
    { remove: deleteFundTransfer, command: vi.mocked(commands.deleteFundTransfer) },
    { remove: deleteDirectTransfer, command: vi.mocked(commands.deleteDirectTransfer) },
  ];

  it.each(DELETIONS)("answers the deletion", async ({ remove, command }) => {
    command.mockResolvedValueOnce({ status: "ok", data: null });
    await expect(remove("entry-1")).resolves.toEqual({ success: true, data: undefined });
    expect(command).toHaveBeenCalledWith("entry-1");
  });

  it.each(DELETIONS)("answers the refusal", async ({ remove, command }) => {
    const error = { code: "TransferNotFound", bank_transfer_id: "entry-1" } as const;
    command.mockResolvedValueOnce({ status: "error", error });
    await expect(remove("entry-1")).resolves.toEqual({ success: false, error });
  });

  it.each(DELETIONS)("answers the infrastructure error", async ({ remove, command }) => {
    command.mockRejectedValueOnce(new Error("ipc down"));
    await expect(remove("entry-1")).resolves.toEqual({
      success: false,
      error: { code: "DatabaseError" },
    });
  });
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
