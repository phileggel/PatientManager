import { act, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { toastService } from "@/ui/components/snackbar";

vi.mock("../gateway", () => ({
  pickDiagnosticReportPath: vi.fn(),
  generateDiagnosticReport: vi.fn(),
}));

import { reportProblem } from "@/ui/components/error";
import { soundService } from "@/ui/sound/soundService";
import * as gateway from "../gateway";
import { ReportProblemDialog } from "./ReportProblemDialog";

const pick = vi.mocked(gateway.pickDiagnosticReportPath);
const write = vi.mocked(gateway.generateDiagnosticReport);
const save = () => userEvent.click(screen.getByRole("button", { name: "Save the report" }));

function open() {
  render(<ReportProblemDialog />);
  act(() => reportProblem.open());
}

describe("ReportProblemDialog (#349)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    pick.mockResolvedValue("/home/me/report.txt");
  });

  it("opens when an error asks for it, and says what the report holds and leaves out", () => {
    render(<ReportProblemDialog />);
    expect(screen.queryByRole("dialog")).toBeNull();

    act(() => reportProblem.open());

    expect(screen.getByRole("dialog")).toHaveTextContent("Report a problem");
    expect(screen.getAllByRole("listitem")).toHaveLength(5);
  });

  it("DGR-S1 — shows the saved file and its code, then closes, and opens again as new", async () => {
    write.mockResolvedValue({ success: true, data: { support_code: "K7QF-2M4X" } });
    open();
    await save();

    expect(screen.getByRole("dialog")).toHaveTextContent("report.txt");
    expect(document.getElementById("report-problem-code")).toHaveTextContent("K7QF-2M4X");
    await userEvent.click(document.getElementById("report-problem-close") as HTMLElement);
    expect(screen.queryByRole("dialog")).toBeNull();

    act(() => reportProblem.open());
    expect(document.getElementById("report-problem-code")).toBeNull();
  });

  it("DGR-S5 — says a refused place in the window, which stays open for another one", async () => {
    write.mockResolvedValueOnce({ success: false, error: { code: "PathRejected" } });
    open();
    await save();

    expect(screen.getByRole("alert")).toHaveTextContent("The selected location is not allowed.");
    expect(screen.queryByRole("button", { name: "Report" })).toBeNull();
    expect(toastService.show).not.toHaveBeenCalled();

    write.mockResolvedValueOnce({ success: true, data: { support_code: "K7QF-2M4X" } });
    await save();
    expect(screen.queryByRole("alert")).toBeNull();
    expect(document.getElementById("report-problem-saved")).not.toBeNull();
    expect(soundService.play).toHaveBeenCalledWith("refused");
  });

  it("stays as it was when no place is chosen", async () => {
    pick.mockResolvedValue(null);
    open();
    await save();

    expect(write).not.toHaveBeenCalled();
    expect(screen.getAllByRole("listitem")).toHaveLength(5);
  });
});
