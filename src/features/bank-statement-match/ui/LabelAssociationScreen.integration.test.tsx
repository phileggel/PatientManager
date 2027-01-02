/**
 * RTL integration tests — LabelAssociationScreen, step 2 of the bank statement
 * import (#697, the validated mocks of #692): one row per label with an
 * « Ignorer » switch, a searchable fund field and a tag for where its link
 * comes from; the header counter; the common footer; the note on a link
 * changed after the matching (BAS-066B).
 *
 * react-i18next is mocked to echo keys, so assertions read stable keys.
 */

import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { BankStatementCorrection, Fund, LabelRow } from "@/bindings";
import { useCacheStore } from "@/infra/cache/store";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) =>
      opts ? `${key}:${JSON.stringify(opts)}` : key,
    i18n: { language: "fr" },
  }),
}));

import { LabelAssociationScreen } from "./LabelAssociationScreen";

const MOCK_FUNDS: Fund[] = [
  { id: "fund-1", fund_identifier: "75", name: "CPAM 75", temp_id: null },
  { id: "fund-2", fund_identifier: "93", name: "Mutuelle Générale", temp_id: null },
];

function makeRow(overrides: Partial<LabelRow> & { label: string }): LabelRow {
  return {
    line_count: 1,
    total_amount: 1000,
    fund_id: null,
    is_rejected: false,
    suggested_fund_id: null,
    suggested_fund_name: null,
    ...overrides,
  };
}

function makeReconciliation(label_rows: LabelRow[]) {
  return {
    lines: [],
    label_rows,
    recap: {
      lines_taken_count: 0,
      total_amount: 0,
      partly_paid_lines: [],
      period_start: null,
      period_end: null,
      period_month: null,
    },
    recorded_line_count: 0,
    already_imported: false,
  };
}

// The four origins: saved and unchanged, newly linked, to link, rejected.
const KNOWN = makeRow({ label: "KNOWN", fund_id: "fund-1" });
const NEW = makeRow({ label: "NEW", fund_id: "fund-2" });
const TODO = makeRow({
  label: "TODO",
  suggested_fund_id: "fund-1",
  suggested_fund_name: "CPAM 75",
});
const REJECTED = makeRow({ label: "REJECTED", is_rejected: true });

// What the saved links gave before any correction: NEW had no fund yet.
const INITIAL = [KNOWN, { ...NEW, fund_id: null }, TODO, REJECTED];

interface Overrides {
  labels?: LabelRow[];
  initial?: LabelRow[];
  onApplyCorrection?: (c: BankStatementCorrection) => Promise<boolean>;
  onContinue?: () => void;
  onCancel?: () => void;
  linksAtMatching?: ReadonlyMap<string, string | null> | null;
}

function renderScreen(overrides: Overrides = {}) {
  const linksAtMatching = overrides.linksAtMatching ?? null;
  return render(
    <LabelAssociationScreen
      reconciliation={makeReconciliation(overrides.labels ?? [KNOWN, NEW, TODO, REJECTED])}
      initialReconciliation={makeReconciliation(overrides.initial ?? INITIAL)}
      isBusy={false}
      onApplyCorrection={overrides.onApplyCorrection ?? vi.fn().mockResolvedValue(true)}
      onContinue={overrides.onContinue ?? vi.fn()}
      onCancel={overrides.onCancel ?? vi.fn()}
      linksAtMatching={linksAtMatching}
    />,
  );
}

function element(id: string): HTMLElement {
  const found = document.getElementById(id);
  if (!found) throw new Error(`#${id} missing`);
  return found;
}

// The real ComboboxField (#807, #820): the user types, then clicks the option it lists.
async function pickFund(
  user: ReturnType<typeof userEvent.setup>,
  fieldId: string,
  typed: string,
  option: string,
) {
  await user.type(element(fieldId), typed);
  await user.click(await screen.findByRole("option", { name: option }));
}

describe("LabelAssociationScreen — step 2 (#697)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useCacheStore.setState({ funds: MOCK_FUNDS });
  });

  it("tags each label by where its link comes from", () => {
    renderScreen();

    expect(element("bank-statement-label-association-chip-KNOWN").textContent).toBe(
      "label_association.chip.known",
    );
    expect(element("bank-statement-label-association-chip-NEW").textContent).toBe(
      "label_association.chip.new",
    );
    expect(element("bank-statement-label-association-chip-TODO").textContent).toBe(
      "label_association.chip.todo",
    );
    expect(element("bank-statement-label-association-chip-REJECTED").textContent).toBe(
      "label_association.chip.rejected",
    );
  });

  it("counts the origins in the header", () => {
    renderScreen();

    const counter = element("bank-statement-label-association-counter").textContent ?? "";
    expect(counter).toContain('label_association.counter.known:{"count":1}');
    expect(counter).toContain('label_association.counter.todo:{"count":1}');
    expect(counter).toContain('label_association.counter.rejected:{"count":1}');
  });

  it("shows a suggestion under the field of a label to link, and a note under a rejected one", () => {
    renderScreen();

    expect(element("bank-statement-label-association-suggestion-TODO").textContent).toContain(
      "CPAM 75",
    );
    expect(element("bank-statement-label-association-row-REJECTED").textContent).toContain(
      "label_association.rejected_note",
    );
  });

  it("bas_036 links the fund suggested once it is clicked, never before (#1274)", async () => {
    const user = userEvent.setup();
    const onApplyCorrection = vi.fn().mockResolvedValue(true);
    renderScreen({ onApplyCorrection });
    expect(onApplyCorrection).not.toHaveBeenCalled();

    await user.click(element("bank-statement-label-association-suggestion-TODO"));

    expect(onApplyCorrection).toHaveBeenCalledExactlyOnceWith({
      type: "LinkFund",
      bank_label: "TODO",
      assignment: { type: "Fund", fund_id: "fund-1" },
    });
  });

  it("ignores a label with its switch", async () => {
    const user = userEvent.setup();
    const onApplyCorrection = vi.fn().mockResolvedValue(true);
    renderScreen({ onApplyCorrection });

    await user.click(element("bank-statement-label-association-ignore-TODO"));

    expect(onApplyCorrection).toHaveBeenCalledWith({
      type: "LinkFund",
      bank_label: "TODO",
      assignment: { type: "Rejected" },
    });
  });

  it("turns a rejected label back to one to link until a fund is picked, sending nothing", async () => {
    const user = userEvent.setup();
    const onApplyCorrection = vi.fn().mockResolvedValue(true);
    renderScreen({ labels: [KNOWN, REJECTED], initial: [KNOWN, REJECTED], onApplyCorrection });

    await user.click(element("bank-statement-label-association-ignore-REJECTED"));

    expect(onApplyCorrection).not.toHaveBeenCalled();
    expect(element("bank-statement-label-association-chip-REJECTED").textContent).toBe(
      "label_association.chip.todo",
    );
    expect(
      (element("bank-statement-label-association-continue") as HTMLButtonElement).disabled,
    ).toBe(true);
  });

  it("test_622_bas_120c_ignoring_again_after_unlocking_disables_the_fund_field", async () => {
    const user = userEvent.setup();
    renderScreen({ labels: [KNOWN, REJECTED], initial: [KNOWN, REJECTED] });
    const fundField = () =>
      element("bank-statement-label-association-fund-REJECTED").querySelector("input") ??
      element("bank-statement-label-association-fund-REJECTED");

    await user.click(element("bank-statement-label-association-ignore-REJECTED"));
    expect((fundField() as HTMLInputElement).disabled).toBe(false);
    await user.click(element("bank-statement-label-association-ignore-REJECTED"));

    expect((fundField() as HTMLInputElement).disabled).toBe(true);
    expect(element("bank-statement-label-association-chip-REJECTED").textContent).toBe(
      "label_association.chip.rejected",
    );
  });

  it("links a label to the fund picked", async () => {
    const user = userEvent.setup();
    const onApplyCorrection = vi.fn().mockResolvedValue(true);
    renderScreen({ onApplyCorrection });

    await pickFund(
      user,
      "bank-statement-label-association-fund-TODO",
      "Mutuelle",
      "Mutuelle Générale",
    );

    expect(onApplyCorrection).toHaveBeenCalledWith({
      type: "LinkFund",
      bank_label: "TODO",
      assignment: { type: "Fund", fund_id: "fund-2" },
    });
  });

  it("#807 — searches a fund by its identifier as well as its name", async () => {
    const user = userEvent.setup();
    const onApplyCorrection = vi.fn().mockResolvedValue(true);
    renderScreen({ onApplyCorrection });

    await pickFund(user, "bank-statement-label-association-fund-TODO", "93", "Mutuelle Générale");

    expect(onApplyCorrection).toHaveBeenCalledWith({
      type: "LinkFund",
      bank_label: "TODO",
      assignment: { type: "Fund", fund_id: "fund-2" },
    });
  });

  it("#810 — a cut label is whole in its hover text", () => {
    renderScreen();

    expect(element("bank-statement-label-association-label-TODO").getAttribute("title")).toBe(
      "TODO",
    );
  });

  it("keeps « Continuer › » off while a label is to link, on once every label is decided", () => {
    const { unmount } = renderScreen();
    expect(
      (element("bank-statement-label-association-continue") as HTMLButtonElement).disabled,
    ).toBe(true);
    unmount();

    renderScreen({ labels: [KNOWN, NEW, REJECTED], initial: [KNOWN, NEW, REJECTED] });
    expect(
      (element("bank-statement-label-association-continue") as HTMLButtonElement).disabled,
    ).toBe(false);
    expect(element("bank-statement-label-association-continue").textContent).toBe(
      "label_association.continue",
    );
  });

  it("back from the matching, returns there and says which link changed (BAS-066B)", async () => {
    const user = userEvent.setup();
    const onContinue = vi.fn();
    renderScreen({
      labels: [KNOWN, NEW, REJECTED],
      initial: [KNOWN, NEW, REJECTED],
      onContinue,
      linksAtMatching: new Map([
        ["KNOWN", "fund-1"],
        ["NEW", "fund-1"],
        ["REJECTED", null],
      ]),
    });

    expect(element("bank-statement-label-association-changed-NEW").textContent).toContain(
      '"count":1',
    );
    expect(document.getElementById("bank-statement-label-association-changed-KNOWN")).toBeNull();
    expect(element("bank-statement-label-association-continue").textContent).toBe(
      "label_association.back_to_matching",
    );

    await user.click(element("bank-statement-label-association-continue"));
    expect(onContinue).toHaveBeenCalledTimes(1);
  });

  it("cancels the whole import from « Tout annuler »", async () => {
    const user = userEvent.setup();
    const onCancel = vi.fn();
    renderScreen({ onCancel });

    await user.click(element("bank-statement-label-association-cancel"));

    expect(onCancel).toHaveBeenCalledTimes(1);
  });
});
