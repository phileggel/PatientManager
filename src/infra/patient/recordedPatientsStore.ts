import { create } from "zustand";
import type { PatientSummary } from "@/bindings";

/** What the user is asked before a patient is created (PAT-021). */
interface RecordedPatientsQuestion {
  /** The name typed. */
  name: string;
  patients: PatientSummary[];
  /** What a recorded patient is wanted for: a procedure takes it, the patients page shows it. */
  use: "choose" | "view";
}

type RecordedPatientsAnswer =
  { kind: "back" } | { kind: "create" } | { kind: "use"; patientId: string };

interface RecordedPatientsState {
  question: RecordedPatientsQuestion | null;
  /** Asks, and gives what the user answers. */
  ask: (question: RecordedPatientsQuestion) => Promise<RecordedPatientsAnswer>;
  answer: (answer: RecordedPatientsAnswer) => void;
}

/** One question at a time: the window that asks it is modal, and the application holds one. */
let settle: (answer: RecordedPatientsAnswer) => void = () => {};

export const useRecordedPatientsStore = create<RecordedPatientsState>((set) => ({
  question: null,
  ask: (question) =>
    new Promise((resolve) => {
      settle = resolve;
      set({ question });
    }),
  answer: (answer) => {
    set({ question: null });
    settle(answer);
  },
}));
