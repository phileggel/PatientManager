import { beforeEach, describe, expect, it, vi } from "vitest";
import { commands } from "@/bindings";
import { readYearlyMetrics } from "./gateway";

vi.mock("@/bindings", () => ({ commands: { readYearlyMetrics: vi.fn() } }));

describe("dashboard gateway (#426)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it("passes the figures on, or the refusal", async () => {
    const data = { categories: [], years: [] };
    vi.mocked(commands.readYearlyMetrics).mockResolvedValueOnce({ status: "ok", data });
    expect(await readYearlyMetrics()).toEqual({ success: true, data });

    const error = { code: "DatabaseError" } as const;
    vi.mocked(commands.readYearlyMetrics).mockResolvedValueOnce({ status: "error", error });
    expect(await readYearlyMetrics()).toEqual({ success: false, error });
  });
});
