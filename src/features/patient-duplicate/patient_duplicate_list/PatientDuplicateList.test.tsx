import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { DuplicatePair } from "@/bindings";
import { PatientDuplicateList } from "./PatientDuplicateList";

const PAIR: DuplicatePair = {
  reason: "SameName",
  first: {
    id: "a",
    name: "Martin Claire",
    ssn: "1234567890123",
    procedure_count: 1,
    latest_procedure_date: "2026-09-12",
  },
  second: {
    id: "b",
    name: "Martin Claire",
    ssn: null,
    procedure_count: 0,
    latest_procedure_date: null,
  },
};

function renderList(overrides: Partial<Parameters<typeof PatientDuplicateList>[0]> = {}) {
  const props = {
    searchTerm: "",
    pairs: [PAIR],
    loading: false,
    loadFailed: false,
    merge: vi.fn().mockResolvedValue(true),
    dismiss: vi.fn().mockResolvedValue(undefined),
    ...overrides,
  };
  render(<PatientDuplicateList {...props} />);
  return props;
}

const message = () => document.getElementById("patient-duplicate-message")?.textContent;

describe("PatientDuplicateList", () => {
  it("test_pdu_012_a_row_shows_each_patients_ssn_and_activity", () => {
    renderList();
    const row = document.getElementById("patient-duplicate-row-a-b");
    expect(row?.textContent).toContain("Martin Claire");
    expect(row?.textContent).toContain("1234567890123");
    expect(row?.textContent).toContain("1 procedure · last on");
    expect(row?.textContent).toContain("No procedure");
  });

  it("pdu_012_one_name_spelled_two_ways_shows_the_first_patients", () => {
    renderList({ pairs: [{ ...PAIR, second: { ...PAIR.second, name: "MARTIN CLAIRE" } }] });
    const row = document.getElementById("patient-duplicate-row-a-b");
    expect(row).toHaveTextContent("Martin Claire");
    expect(row).not.toHaveTextContent("MARTIN CLAIRE");
  });

  it("pdu_019_the_close_and_the_swapped_names_come_under_one_heading_with_both_names", () => {
    const pairOf = (id: string, reason: DuplicatePair["reason"], name: string): DuplicatePair => ({
      reason,
      first: { ...PAIR.first, id: `${id}1` },
      second: { ...PAIR.second, id: `${id}2`, name },
    });
    renderList({
      pairs: [
        PAIR,
        pairOf("s", "SwappedNames", "Claire Martin"),
        pairOf("c", "CloseNames", "Martin Clare"),
      ],
    });

    const row = (id: string) => document.getElementById(`patient-duplicate-row-${id}`);
    expect(screen.getAllByText("Close or swapped names")).toHaveLength(1);
    expect(row("s1-s2")).toHaveTextContent("First and last names swapped");
    expect(row("s1-s2")).toHaveTextContent(/Martin Claire.*Claire Martin/);
    expect(row("c1-c2")).toHaveTextContent("Close names");
    expect(row("a-b")).not.toHaveTextContent(/Close names|swapped/);
  });

  it("shows no heading when every pair has one name", () => {
    renderList();
    expect(document.getElementById("patient-duplicate-close-names")).toBeNull();
  });

  it("test_pdu_015_shows_one_message_while_loading_when_empty_and_on_failure", () => {
    renderList({ loading: true });
    expect(message()).toBe("Loading duplicates...");
  });

  it("test_pdu_015_says_there_is_nothing_to_review", () => {
    renderList({ pairs: [] });
    expect(message()).toBe("No duplicate to review.");
  });

  it("test_pdu_015_says_the_load_failed", () => {
    renderList({ loadFailed: true });
    expect(message()).toContain("The duplicates could not be loaded.");
    expect(screen.getByRole("button", { name: "Report" })).toBeInTheDocument();
  });

  it("test_pdu_014_the_search_hides_the_other_names", () => {
    renderList({ searchTerm: "dupont" });
    expect(message()).toBe("No duplicate to review.");
  });

  it("test_pdu_033_not_a_duplicate_dismisses_the_pair_at_once", async () => {
    const user = userEvent.setup();
    const props = renderList();

    await user.click(screen.getByRole("button", { name: "Not a duplicate" }));

    expect(props.dismiss).toHaveBeenCalledWith(PAIR);
  });

  it("test_pdu_027_the_dialog_closes_when_its_pair_leaves_the_list", async () => {
    const user = userEvent.setup();
    const props = {
      searchTerm: "",
      loading: false,
      loadFailed: false,
      merge: vi.fn().mockResolvedValue(false),
      dismiss: vi.fn(),
    };
    const { rerender } = render(<PatientDuplicateList {...props} pairs={[PAIR]} />);
    await user.click(document.getElementById("patient-duplicate-merge-a-b") as HTMLElement);
    expect(document.getElementById("patient-duplicate-merge-modal")).not.toBeNull();

    rerender(<PatientDuplicateList {...props} pairs={[]} />);

    expect(document.getElementById("patient-duplicate-merge-modal")).toBeNull();
  });

  it("test_pdu_020_merge_opens_the_dialog_for_the_pair", async () => {
    const user = userEvent.setup();
    renderList();

    await user.click(document.getElementById("patient-duplicate-merge-a-b") as HTMLElement);

    expect(document.getElementById("patient-duplicate-merge-modal")).not.toBeNull();
  });
});
