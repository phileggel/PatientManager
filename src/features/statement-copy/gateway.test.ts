import { beforeEach, describe, expect, it, vi } from "vitest";

const mockOpen = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: mockOpen, save: vi.fn() }));

import { pickStatementToCopyPath } from "./gateway";

describe("statement-copy/gateway — pickStatementToCopyPath", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it("shows the PDFs whose name ends in capitals too", async () => {
    mockOpen.mockResolvedValue("/home/alice/STATEMENT.PDF");
    const path = await pickStatementToCopyPath("Select a statement", "Statements");
    expect(path).toBe("/home/alice/STATEMENT.PDF");
    expect(mockOpen).toHaveBeenCalledWith({
      title: "Select a statement",
      multiple: false,
      filters: [{ name: "Statements", extensions: ["pdf", "PDF"] }],
    });
  });
});
