import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

vi.mock("../gateway", () => ({
  pickExportFile: vi.fn(),
  exportDatabase: vi.fn(),
  getAutomaticBackup: vi.fn(() => new Promise(() => {})),
  onAutomaticBackupUpdated: vi.fn(() => () => {}),
}));

import * as gateway from "../gateway";
import { DbBackupModal } from "./DbBackupModal";

describe("DbBackupModal", () => {
  it("shows its translated title, not the translation key", () => {
    render(
      <DbBackupModal
        isOpen
        onClose={vi.fn()}
        diagnosticReport={() => null}
        statementCopy={() => null}
      />,
    );
    expect(screen.getByText("Database backup")).toBeInTheDocument();
    expect(screen.queryByText("modalTitle")).not.toBeInTheDocument();
  });

  it("shows the copy of a statement under the diagnostic report", () => {
    render(
      <DbBackupModal
        isOpen
        onClose={vi.fn()}
        diagnosticReport={() => <p>report</p>}
        statementCopy={() => <p>copy</p>}
      />,
    );
    const report = screen.getByText("report");
    const follows = report.compareDocumentPosition(screen.getByText("copy"));
    expect(follows).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
  });

  it("turns the injected sections off while an export runs", async () => {
    vi.mocked(gateway.pickExportFile).mockResolvedValue({ success: true, data: true });
    vi.mocked(gateway.exportDatabase).mockReturnValue(new Promise(() => {}));
    render(
      <DbBackupModal
        isOpen
        onClose={vi.fn()}
        diagnosticReport={(disabled) => <p>{disabled ? "report off" : "report on"}</p>}
        statementCopy={(disabled) => <p>{disabled ? "copy off" : "copy on"}</p>}
      />,
    );
    expect(screen.getByText("copy on")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Export" }));
    expect(await screen.findByText("copy off")).toBeInTheDocument();
    expect(screen.getByText("report off")).toBeInTheDocument();
    expect(screen.getByText("Exporting…")).toBeInTheDocument();
  });
});
