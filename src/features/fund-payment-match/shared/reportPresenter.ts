import type {
  AutoCorrection,
  CorrectionGroup,
  Fund,
  ReconciliationMatch,
  UnreconciledProcedure,
  UnreconciledRow,
  UnreconciledSection,
} from "@/bindings";
import { logger } from "@/infra/logger";
import { formatCurrency, formatShortDate } from "@/ui/format/formatters";

// FE-side report presenter (FPR-031 to FPR-042, ADR-006): builds Section 1 and 2 of
// `ReportGenerationRequest`; every column, currency and date string is resolved here.

/**
 * Build the `fund_id` → display-label lookup used by FundMismatch row
 * rendering. Pure transform from the funds collection held in the global
 * store; isolated here so consumers don't reimplement it inline.
 */
export function buildFundIdToLabel(funds: readonly Fund[]): Map<string, string> {
  return new Map(funds.map((f) => [f.id, f.name]));
}

export interface CorrectionGroupsInput {
  autoCorrections: Map<string, AutoCorrection>;
  matches: ReconciliationMatch[];
  fundIdToLabel: Map<string, string>;
  locale: string;
  t: (key: string) => string;
}

type CorrectionType =
  | "DisputeAmount"
  | "CreateProcedure"
  | "LinkProcedure"
  | "AmountMismatch"
  | "FundMismatch"
  | "DateMismatch";

// FPR-041 — group display priority order
const PRIORITY_ORDER: readonly CorrectionType[] = [
  "DisputeAmount",
  "CreateProcedure",
  "LinkProcedure",
  "AmountMismatch",
  "FundMismatch",
  "DateMismatch",
] as const;

interface RowEntry {
  sortKey: string;
  text: string;
}

/** The procedure as the application holds it, when the line was matched or linked by hand to it. */
function procedureOf(match: ReconciliationMatch, procedureId: string, linkedLine?: number) {
  switch (match.type) {
    case "SingleMatchIssue":
    case "PerfectSingleMatch":
      return [match.data.db_match].find((p) => p.procedure_id === procedureId);
    case "GroupMatchIssue":
    case "PerfectGroupMatch":
      return match.data.db_matches.find((p) => p.procedure_id === procedureId);
    case "NotFoundIssue":
      // FPA-240A — a procedure linked by hand is one of its line's nearby ones.
      if (match.data.pdf_line.line_index !== linkedLine) return undefined;
      return match.data.nearby_candidates.find((p) => p.procedure_id === procedureId);
    default:
      return undefined;
  }
}

function findMatchData(
  { matches, autoCorrections }: CorrectionGroupsInput,
  procedureId: string,
): { pdfPatient: string; dbDate: string; dbAmount: number | null; dbFundId: string | null } {
  const linkedLine = [...autoCorrections.values()].find(
    ({ LinkProcedure }) => LinkProcedure?.procedure_id === procedureId,
  )?.LinkProcedure?.line_index;
  for (const match of matches) {
    const procedure = procedureOf(match, procedureId, linkedLine);
    if (procedure) {
      return {
        pdfPatient: match.data.pdf_line.patient_name,
        dbDate: procedure.procedure_date,
        dbAmount: procedure.amount,
        dbFundId: procedure.fund_id,
      };
    }
  }
  // #550 — the row is drawn blank: say so.
  logger.warn("[report] a correction's procedure has no match", { procedure_id: procedureId });
  return { pdfPatient: "", dbDate: "", dbAmount: null, dbFundId: null };
}

/** The patient of the line a procedure was linked to by hand (FPA-240). */
function linkedLinePatient(
  matches: ReconciliationMatch[],
  procedureId: string,
  ssn: string,
): string {
  const match = matches.find(
    (m) =>
      m.type === "NotFoundIssue" &&
      m.data.pdf_line.ssn === ssn &&
      m.data.nearby_candidates.some((c) => c.procedure_id === procedureId),
  );
  if (!match) logger.warn("[report] a linked procedure has no line", { procedure_id: procedureId });
  return match?.data.pdf_line.patient_name ?? "";
}

function fundLabel(fundId: string | null, fundIdToLabel: Map<string, string>): string {
  if (!fundId) return "—";
  return fundIdToLabel.get(fundId) ?? fundId;
}

/**
 * Build the per-type row entry for a single correction.
 * Returns null if the correction does not belong to this group.
 */
function rowFor(
  type: CorrectionType,
  correction: AutoCorrection,
  input: CorrectionGroupsInput,
): RowEntry | null {
  const { matches, fundIdToLabel, locale } = input;

  if (type === "DisputeAmount" && correction.DisputeAmount) {
    const { procedure_id, paid_amount } = correction.DisputeAmount;
    const { pdfPatient, dbDate, dbAmount } = findMatchData(input, procedure_id);
    return {
      sortKey: dbDate,
      text: `${pdfPatient} | ${formatShortDate(dbDate, locale)} | ${formatCurrency(dbAmount ?? 0, locale)} → ${formatCurrency(paid_amount, locale)}`,
    };
  }

  if (type === "CreateProcedure" && correction.CreateProcedure) {
    const c = correction.CreateProcedure;
    return {
      sortKey: c.procedure_date,
      text: `${c.patient_name} | ${c.ssn} | ${formatShortDate(c.procedure_date, locale)} | ${c.pdf_fund_label} | ${formatCurrency(c.billed_amount, locale)}`,
    };
  }

  if (type === "LinkProcedure" && correction.LinkProcedure) {
    const { procedure_id, pdf_ssn, pdf_fund_label, payment_date } = correction.LinkProcedure;
    const patient = linkedLinePatient(matches, procedure_id, pdf_ssn);
    return {
      sortKey: payment_date,
      text: `${patient} | ${pdf_ssn} | ${pdf_fund_label} | ${formatShortDate(payment_date, locale)}`,
    };
  }

  // FPA-241 — a negative line linked to what it takes back is listed with the links.
  if (type === "LinkProcedure" && correction.LinkRefund) {
    const { line } = correction.LinkRefund;
    return {
      sortKey: line.payment_date,
      text: `${line.patient_name} | ${line.ssn} | ${line.fund_name} | ${formatShortDate(line.payment_date, locale)}`,
    };
  }

  if (type === "AmountMismatch" && correction.AmountMismatch) {
    const { procedure_id, pdf_amount } = correction.AmountMismatch;
    const { pdfPatient, dbDate, dbAmount } = findMatchData(input, procedure_id);
    return {
      sortKey: dbDate,
      text: `${pdfPatient} | ${formatShortDate(dbDate, locale)} | ${formatCurrency(dbAmount ?? 0, locale)} → ${formatCurrency(pdf_amount, locale)}`,
    };
  }

  if (type === "FundMismatch" && correction.FundMismatch) {
    const { procedure_id, pdf_fund_label } = correction.FundMismatch;
    const { pdfPatient, dbDate, dbFundId } = findMatchData(input, procedure_id);
    const original = fundLabel(dbFundId, fundIdToLabel);
    return {
      sortKey: dbDate,
      text: `${pdfPatient} | ${formatShortDate(dbDate, locale)} | ${original} → ${pdf_fund_label}`,
    };
  }

  if (type === "DateMismatch" && correction.DateMismatch) {
    const { procedure_id, pdf_date } = correction.DateMismatch;
    const { pdfPatient, dbDate } = findMatchData(input, procedure_id);
    return {
      sortKey: dbDate,
      text: `${pdfPatient} | ${formatShortDate(dbDate, locale)} → ${formatShortDate(pdf_date, locale)}`,
    };
  }

  return null;
}

/**
 * Build the Section 2 correction groups for `ReportGenerationRequest`.
 *
 * - Groups are emitted in FPR-041 priority order (DisputeAmount first,
 *   DateMismatch last).
 * - Empty groups are omitted entirely.
 * - Within each group, rows are sorted by date ascending.
 * - Each row is a pre-joined string ready to render.
 */
export function buildCorrectionGroups(input: CorrectionGroupsInput): CorrectionGroup[] {
  const buckets: Record<CorrectionType, RowEntry[]> = {
    DisputeAmount: [],
    CreateProcedure: [],
    LinkProcedure: [],
    AmountMismatch: [],
    FundMismatch: [],
    DateMismatch: [],
  };

  for (const correction of input.autoCorrections.values()) {
    // FPA-257: a split creates one procedure per part, each listed as created.
    if (correction.SplitIntoProcedures) {
      const { line, parts } = correction.SplitIntoProcedures;
      for (const part of parts) {
        buckets.CreateProcedure.push({
          sortKey: part.procedure_date,
          text: `${line.patient_name} | ${line.ssn} | ${formatShortDate(part.procedure_date, input.locale)} | ${line.fund_name} | ${formatCurrency(part.billed_amount ?? 0, input.locale)}`,
        });
      }
      continue;
    }
    for (const type of PRIORITY_ORDER) {
      const row = rowFor(type, correction, input);
      if (row) {
        buckets[type].push(row);
        break;
      }
    }
  }

  const groups: CorrectionGroup[] = [];
  for (const type of PRIORITY_ORDER) {
    const entries = buckets[type];
    if (entries.length === 0) continue;
    entries.sort((a, b) => a.sortKey.localeCompare(b.sortKey));
    groups.push({
      title: input.t(`print.section2.groups.${type}`),
      rows: entries.map((e) => e.text),
    });
  }
  return groups;
}

// ────────────────────────────────────────────────────────────────────────────
// Section 1 — unreconciled procedures (FPR-031, FPR-032, FPR-033)
// ────────────────────────────────────────────────────────────────────────────

/**
 * Build the `unreconciled` field of `ReportGenerationRequest`.
 *
 * - `Empty` variant when `rows` is empty (FPR-032).
 * - `Rows` variant otherwise: each cell is pre-formatted (date, currency)
 *   and the total is summed and formatted on the FE (FPR-033).
 */
export function buildUnreconciledSection(
  rows: UnreconciledProcedure[],
  locale: string,
  t: (k: string) => string,
): UnreconciledSection {
  const heading = t("print.section1.heading");
  if (rows.length === 0) {
    return {
      type: "Empty",
      data: {
        heading,
        empty_message: t("print.section1.empty"),
      },
    };
  }

  const formattedRows: UnreconciledRow[] = rows.map((p) => ({
    date: formatShortDate(p.procedure_date, locale),
    patient: p.patient_name,
    ssn: p.ssn,
    amount: formatCurrency(p.amount, locale),
  }));
  const totalThousandths = rows.reduce((sum, r) => sum + r.amount, 0);

  return {
    type: "Rows",
    data: {
      heading,
      column_headers: {
        date: t("print.columns.date"),
        patient: t("print.columns.patient"),
        ssn: t("print.columns.ssn"),
        amount: t("print.columns.billed"),
      },
      rows: formattedRows,
      total_label: t("print.section1.total"),
      total_value: formatCurrency(totalThousandths, locale),
    },
  };
}
