import { invoke } from "@tauri-apps/api/core";
import { expect, it, vi } from "vitest";
import { addPatient } from "./gateway";

it("DGR-S2 — a failed creation is logged without the patient's name or number", async () => {
  const lines: string[] = [];
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === "log_frontend") {
      lines.push((args as { message: string }).message);
      return undefined;
    }
    throw { code: "DatabaseError" };
  });

  const result = await addPatient("Nom Prenom", "1234567890123", false);

  expect(result.success).toBe(false);
  expect(lines.join("\n")).toContain("Failed to add patient");
  expect(lines.join("\n")).not.toMatch(/Nom|Prenom|1234567890123/);
});
