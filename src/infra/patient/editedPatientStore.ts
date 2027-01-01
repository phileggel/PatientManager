import { create } from "zustand";

interface EditedPatientState {
  /** The patient whose window is open over the current one (PRC-016). */
  patientId: string | null;
  open: (patientId: string) => void;
  close: () => void;
}

/** Any screen opens the window that edits a patient; the application mounts it once. */
export const useEditedPatientStore = create<EditedPatientState>((set) => ({
  patientId: null,
  open: (patientId) => set({ patientId }),
  close: () => set({ patientId: null }),
}));
