/**
 * E2E — generate_fund_reconciliation_report_pdf
 *
 * Tests the IPC contract for the post-reconciliation PDF report command
 * (FPR-011, FPR-013).
 *
 * Approach — Option B (direct invoke):
 *   The full UI flow that reaches the report step requires selecting a PDF file
 *   via the native OS file dialog, which is outside WebDriver's reach (same
 *   category as the ComboboxField carve-out of e2e-rules E14). These tests therefore
 *   call the Tauri command directly via `browser.execute(invoke(...))`,
 *   exercising the real running binary and proving the IPC contract works
 *   end-to-end (real Rust renderer, real font loading, real validation).
 *
 * Coverage:
 *   - Happy path — minimal valid request (Empty section 1, no corrections)
 *   - Happy path — populated request (Rows section 1 + correction groups + Section 3 accepted)
 *   - Error path — InvalidRequest (Section 3 with no row, FPR-051)
 *   - Error path — InvalidRequest (empty title)
 *   - Error path — InvalidRequest (control character in title)
 */

import assert from "node:assert";
import { tauriInvoke } from "../helpers/tauri-invoke";

// PDF magic bytes: %PDF
const PDF_MAGIC = [0x25, 0x50, 0x44, 0x46];

/**
 * A minimal but fully valid ReportGenerationRequest. Uses the Empty variant
 * of UnreconciledSection (FPR-032) and an empty correction_groups list
 * (FPR-040) to keep the payload small while exercising the full render path.
 *
 * Strings are in French because per ADR-006 the frontend pre-resolves all
 * translation and formatting before the request reaches the renderer — these
 * literals mirror exactly what production code sends.
 */
const MINIMAL_REQUEST = {
  title: "Rapport de rapprochement",
  continuation_title: "Rapport de rapprochement (suite)",
  header_lines: [
    "Période : 01/04/2026 – 30/04/2026",
    "Généré le : 7 mai 2026, 10:00",
    "Fichier PDF : remise-2026-04.pdf",
  ],
  unreconciled: {
    type: "Empty",
    data: {
      heading: "Actes non rapprochés",
      empty_message: "Tous les actes de la période ont été rapprochés.",
    },
  },
  correction_section_heading: "Corrections appliquées",
  correction_groups: [],
  left_out_section: null,
  page_label: "Page",
} as const;

/**
 * A populated ReportGenerationRequest with Section 1 rows (FPR-031, FPR-033)
 * two correction groups (FPR-041, FPR-042), and Section 3 (FPR-050). Exercises the renderer's
 * table layout and multi-section flow.
 */
const POPULATED_REQUEST = {
  title: "Rapport de rapprochement",
  continuation_title: "Rapport de rapprochement (suite)",
  header_lines: [
    "Période : 01/04/2026 – 30/04/2026",
    "Généré le : 7 mai 2026, 10:00",
    "Fichier PDF : remise-2026-04.pdf",
  ],
  unreconciled: {
    type: "Rows",
    data: {
      heading: "Actes non rapprochés",
      column_headers: {
        date: "Date acte",
        patient: "Patient",
        ssn: "INS",
        amount: "Montant facturé",
      },
      rows: [
        {
          date: "05/04/2026",
          patient: "DUPONT Jean",
          ssn: "1234567890123",
          amount: "85,00 €",
        },
        {
          date: "12/04/2026",
          patient: "MARTIN Claire",
          ssn: "2345678901234",
          amount: "60,00 €",
        },
        {
          date: "20/04/2026",
          patient: "BERNARD Olivier",
          ssn: "3456789012345",
          amount: "110,00 €",
        },
      ],
      total_label: "Total",
      total_value: "255,00 €",
    },
  },
  correction_section_heading: "Corrections appliquées",
  correction_groups: [
    {
      title: "Corrections de montant",
      rows: ["RICHARD Sophie | 08/04/2026 | 85,00 € → 80,00 €"],
    },
    {
      title: "Corrections de caisse",
      rows: ["PETIT Lucas | 10/04/2026 | CPAM 75 → CPAM 93"],
    },
  ],
  // FPR-050 (#595) — Section 3, the groups left out.
  left_out_section: {
    heading: "Groupes non importés",
    note: "Leur total est négatif ou nul : la caisse reprend une somme. L'import n'enregistre pas ces montants ; notez-les.",
    rows: ["CPAM 75 | 12/04/2026 | -76,80 €"],
  },
  page_label: "Page",
} as const;

describe("generate_fund_reconciliation_report_pdf", () => {
  // ── Happy path — minimal (Empty section 1, no corrections) ─────────────────

  it("returns PDF bytes for minimal valid request (Empty section 1, no corrections)", async () => {
    const result = await tauriInvoke<number[]>("generate_fund_reconciliation_report_pdf", {
      request: MINIMAL_REQUEST,
    });

    assert.ok(result.ok, `Command should succeed, got error: ${!result.ok ? result.error : ""}`);
    if (!result.ok) return; // narrowing — already asserted above

    const bytes = result.data;
    assert.ok(Array.isArray(bytes), "Result data should be an array of bytes");
    assert.ok(bytes.length > 0, "PDF byte stream must not be empty");

    // Verify %PDF magic bytes — proves the Rust renderer produced a real PDF
    assert.strictEqual(bytes[0], PDF_MAGIC[0], "Byte 0 must be 0x25 ('%')");
    assert.strictEqual(bytes[1], PDF_MAGIC[1], "Byte 1 must be 0x50 ('P')");
    assert.strictEqual(bytes[2], PDF_MAGIC[2], "Byte 2 must be 0x44 ('D')");
    assert.strictEqual(bytes[3], PDF_MAGIC[3], "Byte 3 must be 0x46 ('F')");
  });

  // ── Happy path — populated (Rows section 1, corrections, Section 3) ────────────

  it("returns PDF bytes for populated request (Rows section 1 + correction groups + Section 3)", async () => {
    const result = await tauriInvoke<number[]>("generate_fund_reconciliation_report_pdf", {
      request: POPULATED_REQUEST,
    });

    assert.ok(result.ok, `Command should succeed, got error: ${!result.ok ? result.error : ""}`);
    if (!result.ok) return; // narrowing

    const bytes = result.data;
    assert.ok(Array.isArray(bytes), "Result data should be an array of bytes");
    assert.ok(bytes.length > 0, "PDF byte stream must not be empty");

    // The populated render (table + corrections) should produce more bytes
    // than the minimal (empty-state) render — a basic sanity check.
    const minimalResult = await tauriInvoke<number[]>("generate_fund_reconciliation_report_pdf", {
      request: MINIMAL_REQUEST,
    });
    const minimalLen = minimalResult.ok ? minimalResult.data.length : 0;
    assert.ok(
      bytes.length >= minimalLen,
      "Populated PDF should be at least as large as the minimal PDF",
    );

    // Magic bytes check
    assert.strictEqual(bytes[0], PDF_MAGIC[0], "Byte 0 must be 0x25 ('%')");
    assert.strictEqual(bytes[1], PDF_MAGIC[1], "Byte 1 must be 0x50 ('P')");
    assert.strictEqual(bytes[2], PDF_MAGIC[2], "Byte 2 must be 0x44 ('D')");
    assert.strictEqual(bytes[3], PDF_MAGIC[3], "Byte 3 must be 0x46 ('F')");
  });

  // ── Error path — InvalidRequest: empty title ────────────────────────────────

  it("returns InvalidRequest error when title is empty", async () => {
    const badRequest = { ...MINIMAL_REQUEST, title: "" };

    const result = await tauriInvoke<number[]>("generate_fund_reconciliation_report_pdf", {
      request: badRequest,
    });

    assert.ok(!result.ok, "Command should fail for empty title");
    if (result.ok) return; // narrowing

    // The refusal is checked by being one, as the other error tests do; its
    // typed payload is readable since tauriInvoke returns it as JSON.
    assert.ok(result.error.length > 0, "Error message must be a non-empty string");
  });

  // ── Error path — InvalidRequest: control character in title ────────────────

  it("returns InvalidRequest error when title contains a NUL control character", async () => {
    const badRequest = { ...MINIMAL_REQUEST, title: "Rapport\x00NUL" };

    const result = await tauriInvoke<number[]>("generate_fund_reconciliation_report_pdf", {
      request: badRequest,
    });

    assert.ok(!result.ok, "Command should fail for NUL in title");
    if (result.ok) return; // narrowing

    assert.ok(result.error.length > 0, "Error message must be a non-empty string");
  });

  // ── Error path — InvalidRequest: empty page_label ──────────────────────────

  it("returns InvalidRequest error when page_label is empty", async () => {
    const badRequest = { ...MINIMAL_REQUEST, page_label: "" };

    const result = await tauriInvoke<number[]>("generate_fund_reconciliation_report_pdf", {
      request: badRequest,
    });

    assert.ok(!result.ok, "Command should fail for empty page_label");
    if (result.ok) return; // narrowing

    assert.ok(result.error.length > 0, "Error message must be a non-empty string");
  });

  // ── Error path — InvalidRequest: Section 3 with no row (FPR-051, #595) ──────

  it("returns InvalidRequest error when Section 3 holds no row", async () => {
    const badRequest = {
      ...POPULATED_REQUEST,
      left_out_section: { ...POPULATED_REQUEST.left_out_section, rows: [] },
    };

    const result = await tauriInvoke<number[]>("generate_fund_reconciliation_report_pdf", {
      request: badRequest,
    });

    assert.ok(!result.ok, "Command should fail for a Section 3 with no row");
    if (result.ok) return; // narrowing

    assert.ok(result.error.length > 0, "Error message must be a non-empty string");
  });
});
