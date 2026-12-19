import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { DirectPaymentProcedureCandidate } from "@/bindings";
import { useCacheStore } from "@/infra/cache/store";
import { makePatient } from "@/tests/patient.factory";
import { useSelectProceduresPanel } from "./useSelectProceduresPanel";

vi.mock("../gateway", () => ({
  getEligibleProceduresForDirectPayment: vi.fn(),
  getAllEligibleProceduresForDirectPayment: vi.fn(),
  readAllBankTransfers: vi.fn(),
  deleteTransferByType: vi.fn(),
  getUnsettledFundGroups: vi.fn(),
  getAllUnsettledFundGroups: vi.fn(),
  getFundGroupsByIds: vi.fn(),
  createFundTransfer: vi.fn(),
  updateFundTransfer: vi.fn(),
  getTransferFundGroupIds: vi.fn(),
  getProceduresByIds: vi.fn(),
  createDirectTransfer: vi.fn(),
  updateDirectTransfer: vi.fn(),
  getTransferProcedureIds: vi.fn(),
}));

import * as gateway from "../gateway";

const mockGetEligible = vi.mocked(gateway.getEligibleProceduresForDirectPayment);
const mockGetAllEligible = vi.mocked(gateway.getAllEligibleProceduresForDirectPayment);

const makeCandidate = (
  overrides?: Partial<DirectPaymentProcedureCandidate>,
): DirectPaymentProcedureCandidate => ({
  procedure_id: "proc-1",
  patient_id: "pat-1",
  procedure_date: "2026-03-10",
  billed_amount: 50000,
  ...overrides,
});

// Stable callback reference — avoids re-render loops from inline lambdas
const ON_CHANGE = vi.fn();

describe("useSelectProceduresPanel", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useCacheStore.setState({
      patients: [makePatient({ id: "pat-1" })],
    });
  });

  it("fetches eligible procedures when transferDate is set", async () => {
    const candidate = makeCandidate();
    mockGetEligible.mockResolvedValue({ success: true, data: [candidate] });

    const { result } = renderHook(() =>
      useSelectProceduresPanel({
        transferDate: "2026-03-10",
        selectedProcedureIds: [],
        onSelectionChange: ON_CHANGE,
      }),
    );

    await waitFor(() => expect(result.current.filteredCandidates).toHaveLength(1));
    expect(mockGetEligible).toHaveBeenCalledWith("2026-03-10");
    expect(result.current.loading).toBe(false);
  });

  it("#875: the answer of a date left behind does not replace the list of the new one", async () => {
    let answerOld: (answer: Awaited<ReturnType<typeof mockGetEligible>>) => void = () => {};
    mockGetEligible.mockImplementation((date) =>
      date === "2026-03-10"
        ? new Promise((resolve) => {
            answerOld = resolve;
          })
        : Promise.resolve({ success: true, data: [makeCandidate({ procedure_id: "new" })] }),
    );
    const { result, rerender } = renderHook(
      ({ transferDate }) =>
        useSelectProceduresPanel({
          transferDate,
          selectedProcedureIds: [],
          onSelectionChange: ON_CHANGE,
        }),
      { initialProps: { transferDate: "2026-03-10" } },
    );

    rerender({ transferDate: "2026-04-10" });
    await waitFor(() => expect(result.current.filteredCandidates).toHaveLength(1));
    await act(async () =>
      answerOld({ success: true, data: [makeCandidate({ procedure_id: "old" })] }),
    );

    expect(result.current.filteredCandidates.map((c) => c.procedure_id)).toEqual(["new"]);
    expect(result.current.loading).toBe(false);
  });

  it("test_459_without_a_date_the_7_day_list_waits_for_it", async () => {
    const { result } = renderHook(() =>
      useSelectProceduresPanel({
        transferDate: "",
        selectedProcedureIds: [],
        onSelectionChange: ON_CHANGE,
      }),
    );

    await waitFor(() => expect(result.current.loading).toBe(false));
    expect(result.current.needsDate).toBe(true);
  });

  it("test_459_the_broadened_search_runs_without_a_date", async () => {
    mockGetAllEligible.mockResolvedValue({ success: true, data: [] });
    const { result } = renderHook(() =>
      useSelectProceduresPanel({
        transferDate: "",
        selectedProcedureIds: [],
        onSelectionChange: ON_CHANGE,
      }),
    );

    act(() => result.current.handleExpand());

    await waitFor(() => expect(mockGetAllEligible).toHaveBeenCalledTimes(1));
    expect(result.current.isExpanded).toBe(true);
    expect(result.current.needsDate).toBe(false);
  });

  it("clears candidates when transferDate is empty and does not call gateway", async () => {
    const { result } = renderHook(() =>
      useSelectProceduresPanel({
        transferDate: "",
        selectedProcedureIds: [],
        onSelectionChange: ON_CHANGE,
      }),
    );

    await waitFor(() => expect(result.current.loading).toBe(false));
    expect(result.current.filteredCandidates).toHaveLength(0);
    expect(mockGetEligible).not.toHaveBeenCalled();
  });

  it("#869: a failed read is told apart from an empty list", async () => {
    mockGetEligible.mockResolvedValue({ success: false, error: { code: "DatabaseError" } });

    const { result } = renderHook(() =>
      useSelectProceduresPanel({
        transferDate: "2026-03-10",
        selectedProcedureIds: [],
        onSelectionChange: ON_CHANGE,
      }),
    );

    await waitFor(() => expect(result.current.loading).toBe(false));
    expect(result.current.filteredCandidates).toHaveLength(0);
    expect(result.current.loadFailed).toBe(true);
  });

  it("toggleProcedure adds a procedure and reports the ids, the total being the backend's (BSM-072)", async () => {
    const candidate = makeCandidate({ procedure_id: "proc-1", billed_amount: 50000 });
    mockGetEligible.mockResolvedValue({ success: true, data: [candidate] });

    const onSelectionChange = vi.fn();
    const { result } = renderHook(() =>
      useSelectProceduresPanel({
        transferDate: "2026-03-10",
        selectedProcedureIds: [],
        onSelectionChange,
      }),
    );

    await waitFor(() => expect(result.current.filteredCandidates).toHaveLength(1));
    act(() => result.current.toggleProcedure(candidate));

    expect(onSelectionChange).toHaveBeenCalledWith(["proc-1"]);
  });

  it("toggleProcedure removes a procedure already in selectedProcedureIds", async () => {
    const candidate = makeCandidate({ procedure_id: "proc-1", billed_amount: 50000 });
    mockGetEligible.mockResolvedValue({ success: true, data: [candidate] });

    const onSelectionChange = vi.fn();
    const SELECTED = ["proc-1"];
    const { result } = renderHook(() =>
      useSelectProceduresPanel({
        transferDate: "2026-03-10",
        selectedProcedureIds: SELECTED,
        onSelectionChange,
      }),
    );

    await waitFor(() => expect(result.current.filteredCandidates).toHaveLength(1));
    act(() => result.current.toggleProcedure(candidate));

    expect(onSelectionChange).toHaveBeenCalledWith([]);
  });

  it("handleExpand triggers getAllEligibleProceduresForDirectPayment on next fetch", async () => {
    mockGetEligible.mockResolvedValue({ success: true, data: [] });
    const expanded = makeCandidate({ procedure_id: "proc-all", procedure_date: "2026-01-01" });
    mockGetAllEligible.mockResolvedValue({ success: true, data: [expanded] });

    const { result } = renderHook(() =>
      useSelectProceduresPanel({
        transferDate: "2026-03-10",
        selectedProcedureIds: [],
        onSelectionChange: ON_CHANGE,
      }),
    );

    await waitFor(() => expect(result.current.loading).toBe(false));
    act(() => result.current.handleExpand());

    await waitFor(() => expect(mockGetAllEligible).toHaveBeenCalled());
    expect(result.current.isExpanded).toBe(true);
    await waitFor(() => expect(result.current.filteredCandidates).toHaveLength(1));
  });

  it("filteredCandidates in expanded mode filters by patient name", async () => {
    useCacheStore.setState({
      patients: [
        makePatient({ id: "pat-1" }), // name: "Marie Dupont"
        { ...makePatient(), id: "pat-2", name: "Jean Martin" },
      ],
    });
    const candidateMarie = makeCandidate({
      procedure_id: "proc-1",
      patient_id: "pat-1",
      procedure_date: "2026-03-11",
    });
    const candidateJean = makeCandidate({
      procedure_id: "proc-2",
      patient_id: "pat-2",
      procedure_date: "2026-03-10",
    });
    mockGetEligible.mockResolvedValue({ success: true, data: [] });
    mockGetAllEligible.mockResolvedValue({ success: true, data: [candidateMarie, candidateJean] });

    const { result } = renderHook(() =>
      useSelectProceduresPanel({
        transferDate: "2026-03-10",
        selectedProcedureIds: [],
        onSelectionChange: ON_CHANGE,
      }),
    );

    await waitFor(() => expect(result.current.loading).toBe(false));
    act(() => result.current.handleExpand());
    await waitFor(() => expect(result.current.filteredCandidates).toHaveLength(2));

    act(() => result.current.setSearchQuery("jean"));

    expect(result.current.filteredCandidates).toHaveLength(1);
    expect(result.current.filteredCandidates[0]?.procedure_id).toBe("proc-2");
  });

  it("BSM-071: the widened list keeps the backend's order", async () => {
    const older = makeCandidate({ procedure_id: "proc-old", procedure_date: "2026-01-04" });
    const newer = makeCandidate({ procedure_id: "proc-new", procedure_date: "2026-03-09" });
    mockGetEligible.mockResolvedValue({ success: true, data: [] });
    // The backend's answer, deliberately not newest first: the panel must not re-sort it.
    mockGetAllEligible.mockResolvedValue({ success: true, data: [older, newer] });

    const { result } = renderHook(() =>
      useSelectProceduresPanel({
        transferDate: "2026-03-10",
        selectedProcedureIds: [],
        onSelectionChange: ON_CHANGE,
      }),
    );
    await waitFor(() => expect(result.current.loading).toBe(false));
    act(() => result.current.handleExpand());
    await waitFor(() => expect(result.current.filteredCandidates).toHaveLength(2));

    expect(result.current.filteredCandidates.map((p) => p.procedure_id)).toEqual([
      "proc-old",
      "proc-new",
    ]);
  });
});
