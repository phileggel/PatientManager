import { cleanup } from "@testing-library/react";
import { afterEach, vi } from "vitest";
import "@testing-library/jest-dom/vitest";
import i18n from "@/i18n/config";
import { soundService } from "@/ui/sound/soundService";

/**
 * Global test setup
 *
 * - Cleanup React components after each test
 * - Mock Tauri API for isolated testing
 * - Import jest-dom matchers
 */

// Use English in tests so assertions can use English strings
i18n.changeLanguage("en");

afterEach(() => {
  cleanup();
  // A test reads the sounds of its own action, never those of the one before.
  vi.mocked(soundService.play).mockClear();
});

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(() => Promise.resolve(undefined)),
}));

// The service's file, never its folder, which holds a component (TE-14).
vi.mock("@/ui/components/snackbar/toastService", () => ({
  toastService: { show: vi.fn(), showSilently: vi.fn(), subscribe: vi.fn(() => vi.fn()) },
}));

vi.mock("@/ui/sound/soundService", () => ({
  soundService: { play: vi.fn(), listen: vi.fn() },
}));

Object.defineProperty(window, "matchMedia", {
  writable: true,
  value: vi.fn().mockImplementation((query) => ({
    matches: false,
    media: query,
    onchange: null,
    addListener: vi.fn(),
    removeListener: vi.fn(),
    addEventListener: vi.fn(),
    removeEventListener: vi.fn(),
    dispatchEvent: vi.fn(),
  })),
});
