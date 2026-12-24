/**
 * Euros as the screen handles them, thousandths of a euro as the backend records them.
 * The one place that converts; what a user types is rounded first (`roundToCent`).
 */

/**
 * NUM-010 — a typed amount to the nearest cent, half a cent away from zero.
 *
 * The decimal point is moved in the number's own digits, not by multiplying:
 * `1.005 * 100` is 100.49999999999999.
 */
export function roundToCent(euros: number): number {
  // Below, JavaScript writes the number with an exponent of its own.
  if (Math.abs(euros) < 1e-6) return 0;
  const cents = Math.round(Number(`${Math.abs(euros)}e2`));
  // `|| 0`: a tiny negative is 0, not -0, which would show its sign.
  return (Math.sign(euros) * cents) / 100 || 0;
}

/** Changes no recorded amount: one with a third decimal goes to euros and back as it was. */
export function toThousandths(euros: number): number;
export function toThousandths(euros: number | null): number | null;
export function toThousandths(euros: number | null): number | null {
  return euros === null ? null : Math.round(euros * 1000);
}

export function toEuros(thousandths: number): number;
export function toEuros(thousandths: number | null): number | null;
export function toEuros(thousandths: number | null): number | null {
  return thousandths === null ? null : thousandths / 1000;
}
