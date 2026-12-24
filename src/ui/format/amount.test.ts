import { describe, expect, it } from "vitest";
import { roundToCent, toEuros, toThousandths } from "./amount";

describe("roundToCent (NUM-010)", () => {
  it.each([
    [42.505, 42.51],
    [42.504, 42.5],
    [1.005, 1.01],
    [8.575, 8.58],
    [0.005, 0.01],
    [-42.505, -42.51],
    [-1.005, -1.01],
    [42.5, 42.5],
    [0, 0],
    [0.0000001, 0],
    [-0.001, 0],
  ])("rounds %d to %d, half a cent away from zero", (typed, recorded) => {
    expect(roundToCent(typed)).toBe(recorded);
  });
});

describe("toThousandths and toEuros", () => {
  it.each([
    [42.51, 42_510],
    [1.1, 1_100],
    [-76.8, -76_800],
    [null, null],
  ])("%d euros is %d thousandths, and back", (euros, thousandths) => {
    expect(toThousandths(euros)).toBe(thousandths);
    expect(toEuros(thousandths)).toBe(euros);
  });

  it("keeps an amount already recorded with a third decimal", () => {
    expect(toThousandths(toEuros(42_505))).toBe(42_505);
  });
});
