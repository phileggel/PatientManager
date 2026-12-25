/**
 * The confirmation of a link to another patient's procedure (FPA-247): what it says.
 */

import type { LineSsnHolder, NotFoundCandidate } from "@/bindings";

type Text = { key: string; name?: string };

/** The two sentences: who holds the SSN, then what the link does. */
export function linkConfirmTexts(
  ssnHolder: LineSsnHolder,
  candidate: NotFoundCandidate,
): { holder: Text; effect: Text } {
  return {
    holder: ssnHolder.name
      ? { key: "results.link_confirm.holder", name: ssnHolder.name }
      : { key: "results.link_confirm.holder_unnamed" },
    effect: candidate.patient_name
      ? { key: "results.link_confirm.effect", name: candidate.patient_name }
      : { key: "results.link_confirm.effect_unnamed" },
  };
}
