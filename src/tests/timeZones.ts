import { vi } from "vitest";

/** West of UTC, then east of it: a day read as midnight UTC is the day before in the first. */
export const TIME_ZONES = ["America/Los_Angeles", "Pacific/Auckland"];

/** Every date of the test is then read in `zone`, until `vi.unstubAllEnvs()`. */
export function setTimeZone(zone: string) {
  vi.stubEnv("TZ", zone);
}
