import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { StatementCopy } from "@/bindings";
import { toastService } from "@/ui/components/snackbar";

vi.mock("../gateway", () => ({
  pickStatementToCopyPath: vi.fn(),
  pickStatementCopyPath: vi.fn(),
  prepareStatementCopy: vi.fn(),
  saveStatementCopy: vi.fn(),
  discardStatementCopy: vi.fn(),
}));

import { soundService } from "@/ui/sound/soundService";
import * as gateway from "../gateway";
import { StatementCopySection } from "./StatementCopySection";

const pick = vi.mocked(gateway.pickStatementToCopyPath);
const pickDestination = vi.mocked(gateway.pickStatementCopyPath);
const prepare = vi.mocked(gateway.prepareStatementCopy);
const write = vi.mocked(gateway.saveStatementCopy);

const PAID = "02/05/2025 48102 CPAM n° 417 LOREAU ODILE 2990412345678 SF 28/04/2025 38,40 €";
const MASKED = "99/99/9999 9999 XXXX X° 999 XXXX XXXXXXX 9999 XX 99/99/9999 99,99 €";
const COPY: StatementCopy = {
  read_count: 42,
  unread_lines: [{ page: 2, line: 3, text: MASKED }],
  lines: [PAID, MASKED],
};

const click = (name: string) => userEvent.click(screen.getByRole("button", { name }));

async function choose() {
  render(<StatementCopySection disabled={false} />);
  await click("Choose a statement");
}

/** What six presses of Tab reach in the open window. */
async function reachedWithTab() {
  screen.getByRole("dialog").focus();
  const reached = new Set<Element | null>();
  for (let press = 0; press < 6; press++) {
    await userEvent.tab();
    reached.add(document.activeElement);
  }
  return reached;
}

describe("StatementCopySection", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    pick.mockResolvedValue("/home/me/statement.pdf");
    pickDestination.mockResolvedValue("/home/me/copies/copy.txt");
    prepare.mockResolvedValue({ success: true, data: COPY });
    write.mockResolvedValue({ success: true, data: undefined });
    vi.mocked(gateway.discardStatementCopy).mockResolvedValue();
  });

  it("is off while an export or a restore runs", () => {
    render(<StatementCopySection disabled />);
    expect(screen.getByRole("button", { name: "Choose a statement" })).toBeDisabled();
  });

  it("does nothing when no statement is chosen", async () => {
    pick.mockResolvedValue(null);
    await choose();
    expect(prepare).not.toHaveBeenCalled();
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("ASC-S1: shows the copy before it is saved, then where it went", async () => {
    await choose();
    expect(prepare).toHaveBeenCalledWith("/home/me/statement.pdf");
    expect(screen.getByRole("dialog")).toHaveTextContent(PAID);
    expect(write).not.toHaveBeenCalled();

    await click("Save the copy");
    expect(write).toHaveBeenCalledWith("/home/me/copies/copy.txt");
    expect(pickDestination.mock.calls[0]?.[1]).toBe("anonymised-statement.txt");
    expect(screen.getByRole("dialog")).toHaveTextContent("copy.txt");

    await userEvent.click(document.getElementById("statement-copy-close") as HTMLElement);
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(soundService.play).toHaveBeenCalledWith("saved");
  });

  it("ASC-S2: lists a line not recognised with its page and its line", async () => {
    await choose();
    expect(screen.getByText("42 lines read, 1 line not recognised.")).toBeInTheDocument();
    expect(screen.getByRole("listitem")).toHaveTextContent(`Page 2, line 3${MASKED}`);
  });

  it("the copy and the lines not recognised can be reached with the keyboard", async () => {
    await choose();
    const reached = await reachedWithTab();
    expect(reached).toContain(screen.getByRole("region", { name: "The copy" }));
    expect(reached).toContain(screen.getByRole("region", { name: "Lines not recognised" }));
  });

  it("says so when every line is read, with no list", async () => {
    prepare.mockResolvedValue({ success: true, data: { ...COPY, unread_lines: [] } });
    await choose();
    expect(screen.getByText("42 lines read, all recognised.")).toBeInTheDocument();
    expect(screen.queryByRole("list")).toBeNull();
  });

  it("ASC-S4: says that no payment line is recognised, and offers no copy", async () => {
    prepare.mockResolvedValue({ success: false, error: { code: "NothingToCopy" } });
    await choose();
    expect(screen.getByRole("alert")).toHaveTextContent("No payment line recognised");
    expect(screen.queryByRole("button", { name: "Save the copy" })).toBeNull();
    expect(soundService.play).toHaveBeenCalledWith("refused");
  });

  it("ASC-034: gives each place of a refused copy and what it holds, and offers no save", async () => {
    prepare.mockResolvedValue({
      success: false,
      error: {
        code: "HoldsRealData",
        places: [
          { page: 1, line: 2, kind: "Name" },
          { page: 1, line: 2, kind: "Ssn" },
        ],
      },
    });
    await choose();
    expect(screen.getAllByRole("listitem").map((item) => item.textContent)).toEqual([
      "Page 1, line 2a patient's name",
      "Page 1, line 2a social security number",
    ]);
    expect(screen.queryByRole("button", { name: "Save the copy" })).toBeNull();
  });

  it("the places of a refused copy can be reached with the keyboard", async () => {
    prepare.mockResolvedValue({
      success: false,
      error: { code: "HoldsRealData", places: [{ page: 1, line: 2, kind: "Name" }] },
    });
    await choose();
    const reached = await reachedWithTab();
    expect(reached).toContain(screen.getByRole("region", { name: "The copy cannot be saved" }));
    expect(soundService.play).toHaveBeenCalledWith("refused");
  });

  it("ASC-031: a file that cannot be read is said in a message, with no window", async () => {
    prepare.mockResolvedValue({ success: false, error: { code: "PdfExtractionFailed" } });
    await choose();
    expect(toastService.show).toHaveBeenCalledWith("error", expect.stringContaining("PDF"));
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("a choice that throws is said, and another can be made", async () => {
    prepare.mockRejectedValue(new Error("lost"));
    await choose();
    expect(toastService.show).toHaveBeenCalledWith("error", expect.any(String));
    expect(screen.getByRole("button", { name: "Choose a statement" })).toBeEnabled();
  });

  it.each([
    {
      how: "refused",
      fail: () => write.mockResolvedValueOnce({ success: false, error: { code: "PathRejected" } }),
    },
    { how: "thrown", fail: () => write.mockRejectedValueOnce(new Error("lost")) },
  ])("a save $how is said in the window, which can save elsewhere", async ({ fail }) => {
    fail();
    await choose();
    await click("Save the copy");
    expect(screen.getByRole("alert")).toBeInTheDocument();
    expect(soundService.play).toHaveBeenCalledWith("refused");

    await click("Save the copy");
    await waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
    expect(screen.getByRole("dialog")).toHaveTextContent("copy.txt");
  });

  it("ASC-014: a copy is given up on a cancel, and when the backup window closes", async () => {
    const { unmount } = render(<StatementCopySection disabled={false} />);
    await click("Choose a statement");
    expect(gateway.discardStatementCopy).not.toHaveBeenCalled();
    await click("Cancel");
    expect(gateway.discardStatementCopy).toHaveBeenCalledTimes(1);
    unmount();
    expect(gateway.discardStatementCopy).toHaveBeenCalledTimes(2);
  });

  it("stays on the copy when no place is chosen, and closes on a cancel", async () => {
    pickDestination.mockResolvedValue(null);
    await choose();
    await click("Save the copy");
    expect(write).not.toHaveBeenCalled();
    await click("Cancel");
    expect(screen.queryByRole("dialog")).toBeNull();
  });
});
