/**
 * NSE's calendar for the charts' bars to come (crates/core `Calendar`), as the
 * server has it: its holidays, and the days with hours of their own that
 * `sessions.json` adds — a Budget Saturday, Muhurat trading's hour. Until it is
 * in, the space ahead leaves out nights and weekends alone.
 */
const MINUTE = 60_000;
/** Mumbai's midnight, minutes before UTC's. */
const IST = 330;

export interface Holidays {
  /** Days since the epoch. */
  closed: Float64Array;
  /** `[day, open, close, …]`, ms after UTC midnight. */
  special: Float64Array;
}

/** The server's answer (`GET /api/nse/calendar`) as the engine takes it; null where it is none. */
export function readHolidays(v: unknown): Holidays | null {
  const { closed, special } = (v ?? {}) as { closed?: unknown; special?: unknown };
  const numbers = (l: unknown): l is number[] => Array.isArray(l) && l.every(Number.isFinite);
  if (!numbers(closed) || !Array.isArray(special) || !special.every((s) => numbers(s) && s.length === 3)) return null;
  return { closed: Float64Array.from(closed), special: Float64Array.from((special as number[][]).flatMap(([day, open, close]) => [day!, (open! - IST) * MINUTE, (close! - IST) * MINUTE])) };
}

let held: Promise<Holidays | null> | null = null;

/** Asked once, with the first Indian chart; again with the next where it failed. */
export function holidays(): Promise<Holidays | null> {
  held ??= fetch('/api/nse/calendar')
    .then((r) => r.json())
    .then(readHolidays)
    .catch(() => (held = null));
  return held;
}
