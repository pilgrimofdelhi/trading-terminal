/** A price remembered over a split's ex-date, for the alerts on Indian stocks (stock-alerts.ts). */

/** Mumbai's day, days since the epoch. */
export const istDay = (ms: number): number => Math.floor((ms + 19_800_000) / 86_400_000);

/**
 * The price before `cur` in today's shares: on a split's ex-date a page open
 * since yesterday remembers yesterday's, five times today's for no fall at all.
 */
export function carried(prev: number | null, cur: number, splits: readonly { day: number; factor: number }[] | null | undefined, today: number): number | null {
  if (prev === null) return null;
  const factor = (splits ?? []).reduce((f, s) => (s.day === today ? f * s.factor : f), 1);
  return Math.abs(Math.log((prev * factor) / cur)) < Math.abs(Math.log(prev / cur)) ? prev * factor : prev;
}
