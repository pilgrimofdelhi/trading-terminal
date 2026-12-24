/**
 * NSE's calendar for the charts' bars to come (crates/core `Calendar`): the
 * holidays built in (lib/market-clock) at once, then the server's, which holds
 * what `sessions.json` adds — a Budget Saturday, Muhurat trading's hour.
 */
import { NSE_HOLIDAYS } from '../lib/market-clock';

const DAY = 86_400_000;
const MINUTE = 60_000;
/** Mumbai's midnight, before UTC's. */
const IST = 330;

export interface Holidays {
  /** Days since the epoch. */
  closed: Float64Array;
  /** `[day, open, close, …]`, ms after UTC midnight. */
  special: Float64Array;
}

let held: Holidays = { closed: Float64Array.from(Object.keys(NSE_HOLIDAYS), (d) => Date.parse(d) / DAY), special: new Float64Array() };

export const holidays = (): Holidays => held;

/** The server's answer as the engine takes it, or null where it is none. */
export function read(v: unknown): Holidays | null {
  const { closed, special } = (v ?? {}) as { closed?: unknown; special?: unknown };
  const numbers = (l: unknown, n: number): l is number[] => Array.isArray(l) && l.length === n && l.every(Number.isFinite);
  if (!Array.isArray(closed) || !numbers(closed, closed.length) || !Array.isArray(special) || !special.every((s) => numbers(s, 3))) return null;
  return { closed: Float64Array.from(closed), special: Float64Array.from((special as number[][]).flatMap(([day, open, close]) => [day!, (open! - IST) * MINUTE, (close! - IST) * MINUTE])) };
}

let asked = false;
/** The server's, asked for with the first Indian chart; `then` when they come. */
export function askHolidays(then: () => void): void {
  if (asked) return;
  asked = true;
  fetch('/api/nse/calendar')
    .then((r) => (r.ok ? r.json() : null))
    .then((v) => {
      const got = read(v);
      if (!got) return;
      held = got;
      then();
    })
    // The built-in ones stand; the next chart asks again.
    .catch(() => void (asked = false));
}
