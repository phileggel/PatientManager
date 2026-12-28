/**
 * The type given to the last procedure added on this computer (PRC-021), kept between two
 * starts of the application like the last folder of an import (`lastFolderStore.ts`).
 */

const STORAGE_KEY = "procedure-last-type";

export function getLastTypeId(): string | null {
  return localStorage.getItem(STORAGE_KEY);
}

export function setLastTypeId(typeId: string): void {
  localStorage.setItem(STORAGE_KEY, typeId);
}
