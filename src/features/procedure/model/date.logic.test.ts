/// <reference types="vitest/globals" />

import { getMonthName } from "./date.logic";

describe("getMonthName", () => {
  test("returns localized month name for the given month number and locale", () => {
    expect(getMonthName(1, "en-US")).toBe("January");
    expect(getMonthName(6, "en-US")).toBe("June");
    expect(getMonthName(12, "en-US")).toBe("December");
  });

  test("uses the locale tag, e.g. fr-FR yields French", () => {
    expect(getMonthName(1, "fr-FR")).toBe("janvier");
    expect(getMonthName(8, "fr-FR")).toBe("août");
  });
});
