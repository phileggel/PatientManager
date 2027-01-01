import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it, vi } from "vitest";
import type { DuplicatePair } from "@/bindings";
import { SnackbarLayer, useSnackbar } from "@/ui/components/snackbar";
import * as gateway from "./gateway";
import { PatientDuplicateManager } from "./PatientDuplicateManager";

vi.mock("./gateway");
// The real service: the test setup replaces it everywhere else.
vi.unmock("@/ui/components/snackbar/toastService");

const patient = (id: string) => ({
  id,
  name: "Martin Claire",
  ssn: null,
  procedure_count: 0,
  latest_procedure_date: null,
});
const PAIR: DuplicatePair = { reason: "SameName", first: patient("a"), second: patient("b") };

function Page() {
  const { snackbars, dismissSnackbar } = useSnackbar();
  return (
    <>
      <PatientDuplicateManager />
      <SnackbarLayer snackbars={snackbars} onDismiss={dismissSnackbar} />
    </>
  );
}

it("pdu_027 says that the pair of a refused merge is gone, its dialog closed (#1273)", async () => {
  vi.mocked(gateway.listPatientDuplicates)
    .mockResolvedValueOnce({ success: true, data: [PAIR] })
    .mockImplementation(async () => {
      await new Promise((done) => setTimeout(done, 20));
      return { success: true, data: [] };
    });
  vi.mocked(gateway.mergePatients).mockResolvedValue({
    success: false,
    error: { code: "PatientNotFound" },
  });
  const user = userEvent.setup();
  render(<Page />);

  await user.click(await screen.findByRole("button", { name: /^merge/i }));
  const dialog = screen.getByRole("dialog");
  const confirm = dialog.querySelector('button[id$="confirm"], button[id$="submit"]');
  await user.click(confirm as HTMLElement);
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  await waitFor(() => expect(document.querySelector('[id^="snackbar-"]')).toBeInTheDocument());
});
