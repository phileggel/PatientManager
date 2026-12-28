import { afterEach, describe, expect, it, vi } from "vitest";
import { toastService } from "./toastService";

// The real service: the test setup replaces it everywhere else.
vi.unmock("@/ui/components/snackbar/toastService");

describe("toastService", () => {
  afterEach(() => {
    vi.unstubAllEnvs();
    delete window.__e2eSnackbars;
  });

  it("tells its listeners outside the E2E build", () => {
    const listener = vi.fn();
    const unsubscribe = toastService.subscribe(listener);

    const action = { label: "Show it", onClick: vi.fn() };
    toastService.show("success", "saved", action);
    unsubscribe();

    expect(listener).toHaveBeenCalledWith("success", "saved", action);
  });

  it("hides the snackbars in the E2E build unless a test asks for them", () => {
    vi.stubEnv("MODE", "e2e");
    const listener = vi.fn();
    const unsubscribe = toastService.subscribe(listener);

    toastService.show("success", "hidden");
    window.__e2eSnackbars = true;
    toastService.show("info", "shown");
    unsubscribe();

    expect(listener).toHaveBeenCalledTimes(1);
    expect(listener).toHaveBeenCalledWith("info", "shown", undefined);
  });
});
