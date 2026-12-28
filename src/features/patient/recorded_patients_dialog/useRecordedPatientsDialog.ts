import { useEffect } from "react";
import { useRecordedPatientsStore } from "@/infra/patient/recordedPatientsStore";

export const BACK_ID = "recorded-patients-back";

/** The question a creation asks (PAT-021), with the focus on the answer that records nothing. */
export function useRecordedPatientsDialog() {
  const question = useRecordedPatientsStore((state) => state.question);
  const answer = useRecordedPatientsStore((state) => state.answer);

  useEffect(() => {
    if (question) document.getElementById(BACK_ID)?.focus();
  }, [question]);

  return { question, answer };
}
