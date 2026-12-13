import { render, screen, within } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";
import "@/i18n/config";
import i18n from "i18next";
import type { BlockedMonth } from "@/bindings";
import { BlockedMonthSection } from "./BlockedMonthSection";

const blocked: BlockedMonth = {
  sheet: "Fév",
  month: "2026-02",
  procedures: [
    {
      procedure_id: "held",
      procedure_date: "2026-02-03",
      patient_name: "Claire Exemple",
      billed_amount: 76_800,
      payment_status: "FUND_PAID",
      holds: [
        {
          kind: "OtherRefund",
          date: "2026-03-20",
          amount: -60_000,
          patient_name: "Inès Exemple",
        },
        { kind: "BankEntry", date: "2026-03-02", amount: 412_300, entry_type: "FUND_WIRE" },
        {
          kind: "FundPayment",
          date: "2026-02-27",
          amount: 412_300,
          fund_name: "CPAM n° 93",
          other_month_procedures: 5,
        },
      ],
    },
    {
      procedure_id: "refunded",
      procedure_date: "2026-02-17",
      patient_name: "Inès Exemple",
      billed_amount: 76_800,
      payment_status: "OVERPAID",
      holds: [{ kind: "Refund", date: "2026-03-25", amount: -76_800 }],
    },
    {
      procedure_id: "written-off",
      procedure_date: "2026-02-24",
      patient_name: null,
      billed_amount: 45_000,
      payment_status: "CREATED",
      holds: [{ kind: "WriteOff", date: "2026-04-30" }],
    },
    {
      procedure_id: "status-alone",
      procedure_date: "2026-02-25",
      patient_name: "Hugo Exemple",
      billed_amount: 30_000,
      payment_status: "RECONCILED",
      holds: [],
    },
  ],
};

/** The text of each cell of a body row, its spaces made plain. */
function cellsOf(row: number): string[] {
  const body = screen.getAllByRole("row")[row + 1] as HTMLElement;
  return within(body)
    .getAllByRole("cell")
    .map((cell) => (cell.textContent ?? "").replace(/[\u00a0\u202f]/g, " "));
}

beforeEach(async () => {
  await i18n.changeLanguage("fr");
});

describe("BlockedMonthSection (EXI-163 to EXI-167)", () => {
  it("exi-s6 names the other patient's refund, the wire, then the payment and its other months", () => {
    render(<BlockedMonthSection blocked={blocked} />);

    expect(screen.getByRole("region", { name: "Février 2026 bloqué par 4 actes" })).toBeVisible();
    expect(cellsOf(0).slice(0, 4)).toEqual(["03/02/2026", "Claire Exemple", "76,80 €", "Réglé"]);
    const undo = screen
      .getAllByRole("listitem")
      .slice(0, 3)
      .map((item) => (item.textContent ?? "").replace(/[\u00a0\u202f]/g, " "));
    expect(undo).toEqual([
      "Remboursement du 20/03/2026, Inès Exemple, -60,00 €Page « Saisie des Actes »",
      "Virement de caisse du 02/03/2026, 412,30 €Page « Virements de caisse »",
      "Paiement annoncé du 27/02/2026, CPAM n° 93, 412,30 €Page « Paiements de caisse annoncés »Ce paiement contient aussi 5 actes d'autres mois, à rapprocher de nouveau.",
    ]);
  });

  it("names an own refund, a write-off, and nothing when the status alone blocks", () => {
    render(<BlockedMonthSection blocked={blocked} />);

    expect(cellsOf(1).slice(3)).toEqual([
      "Trop-perçu",
      "Remboursement du 25/03/2026, -76,80 €Page « Saisie des Actes »",
    ]);
    expect(cellsOf(2).slice(1)).toEqual([
      "—",
      "45,00 €",
      "Créé",
      "Passage en perte du 30/04/2026Page « Saisie des Actes »",
    ]);
    expect(cellsOf(3)[4]).toBe("—");
  });
});
