import { act, renderHook } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { setTimeZone, TIME_ZONES } from "@/tests/timeZones";
import { useDateField } from "./useDateField";

/** Types `text` into the field, as a keyboard edit does. */
function type(result: { current: ReturnType<typeof useDateField> }, text: string) {
  act(() =>
    result.current.handleInputChange({
      target: { value: text },
    } as React.ChangeEvent<HTMLInputElement>),
  );
}

function sent(onChange: ReturnType<typeof vi.fn>) {
  return onChange.mock.calls.map(([e]) => e.target.value);
}

describe("useDateField", () => {
  it("ticket #452: emptying the text by keyboard reports an empty value", () => {
    const onChange = vi.fn();
    const { result } = renderHook(() => useDateField("2026-03-10", onChange, "fr-FR"));

    type(result, "");

    expect(sent(onChange)).toEqual([""]);
  });

  it("ticket #452: a partly retyped date is reported as typed, never the previous date", () => {
    const onChange = vi.fn();
    const { result, rerender } = renderHook(({ value }) => useDateField(value, onChange, "fr-FR"), {
      initialProps: { value: "2026-03-10" },
    });

    type(result, "10/03/20");
    rerender({ value: "10/03/20" });

    expect(sent(onChange)).toEqual(["10/03/20"]);
    expect(result.current.displayValue).toBe("10/03/20");
  });

  it("ticket #452: a partial text shaped like an ISO prefix is shown as typed", () => {
    const onChange = vi.fn();
    const { result, rerender } = renderHook(({ value }) => useDateField(value, onChange, "fr-FR"), {
      initialProps: { value: "" },
    });

    type(result, "2026-03");
    rerender({ value: "2026-03" });

    expect(result.current.displayValue).toBe("2026-03");
  });

  it.each([
    ["31/11/2026", "fr-FR"],
    ["31/11/2026", "en-GB"],
    ["29/02/2026", "fr-FR"],
    ["12/13/2026", "fr-FR"],
  ])("ticket #1333: %s in %s, a day that does not exist, stays as typed", (text, locale) => {
    const onChange = vi.fn();
    const { result, rerender } = renderHook(({ value }) => useDateField(value, onChange, locale), {
      initialProps: { value: "" },
    });

    type(result, text);
    rerender({ value: sent(onChange)[0] });

    expect(sent(onChange)).toEqual([text]);
    expect(result.current.displayValue).toBe(text);
  });

  it("a complete date is reported in ISO form", () => {
    const onChange = vi.fn();
    const { result } = renderHook(() => useDateField("", onChange, "fr-FR"));

    type(result, "10/03/2026");

    expect(sent(onChange)).toEqual(["2026-03-10"]);
  });
});

describe.each(TIME_ZONES)("useDateField in %s (#1146)", (zone) => {
  afterEach(() => {
    vi.unstubAllEnvs();
  });

  it("shows the day it is given", () => {
    setTimeZone(zone);

    const { result } = renderHook(() => useDateField("2026-03-01", vi.fn(), "fr-FR"));

    expect(result.current.displayValue).toBe("01/03/2026");
  });
});
