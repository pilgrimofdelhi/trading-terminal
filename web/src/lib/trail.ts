/**
 * The trailing stop's rule: 15% under the average price first, then 20% under
 * the highest close since the first buy, whichever is higher; decided on closes
 * alone. Pure. The server works out the same and looks at each day's close
 * (bins/server tradebook/trail.rs, where the rule is written down whole); this
 * is for what is shown before it is saved, and for stops kept in this browser.
 */
import { authHeaders } from './owner';
import { istDay } from './screen-export';

export const TRAIL_FIRST = 15;
export const TRAIL_UNDER = 20;

export interface TrailRule {
  /** Percent under the average, and under the highest close since. */
  first: number;
  trail: number;
  avg: number;
  /** `YYYY-MM-DD`: the first buy of the shares held. */
  since: string;
  /** The day the average is of: a split after it is in it no more than in the prices of then. */
  terms?: string;
}
/** A day's close: `YYYY-MM-DD` and the price. */
export type Close = readonly [day: string, close: number];

export interface TrailWalk {
  /** What the next close is held against. */
  level: number;
  high: { day: string; price: number } | null;
  /** The first close at or under it: when it would have sold. */
  sold: { day: string; price: number } | null;
  /** The last close, and whether it is under. */
  close: { day: string; price: number; under: boolean } | null;
}

const paise = (v: number) => Math.round(v * 100 + 1e-7) / 100;
export const levelOf = (r: Pick<TrailRule, 'first' | 'trail' | 'avg'>, high: number): number => paise(Math.max(r.avg * (1 - r.first / 100), high * (1 - r.trail / 100)));
export const percentOk = (v: number): boolean => v >= 1 && v <= 90;

export function walkTrail(r: TrailRule, closes: readonly Close[]): TrailWalk {
  const out: TrailWalk = { level: levelOf(r, 0), high: null, sold: null, close: null };
  for (const [day, price] of closes) {
    if (day < r.since || !(price > 0)) continue;
    if (!out.high || price > out.high.price) out.high = { day, price };
    out.level = levelOf(r, out.high.price);
    const under = price <= out.level;
    if (under) out.sold ??= { day, price };
    out.close = { day, price, under };
  }
  return out;
}

/** A close this far under the day before's is no day's trading: NSE's bands stop most stocks at 20%. */
const FALL = 0.65;
/** The first such day after `after`, and what is left of the price; the server knows more of why (tradebook/trail.rs `Odd`). */
export function oddFall(closes: readonly Close[], after: string): { day: string; factor: number } | null {
  for (let i = 1; i < closes.length; i += 1) {
    const [[, before], [day, close]] = [closes[i - 1]!, closes[i]!];
    if (day > after && before > 0 && close / before < FALL) return { day, factor: close / before };
  }
  return null;
}

/** The last day whose close is in at `now`: today's from 16:30 in India. */
export function lastIn(now: number): string {
  const minute = ((now + 330 * 60_000) / 60_000) % 1440;
  return new Date((istDay(now) - (minute >= 990 ? 0 : 1)) * 86_400_000).toISOString().slice(0, 10);
}

const held = new Map<string, { at: number; got: Promise<Close[]> }>();
/** A stock's daily closes that are in, oldest first, adjusted as its chart is; kept ten minutes. Throws where they cannot be read. */
export function closesOf(market: string): Promise<Close[]> {
  const kept = held.get(market);
  if (kept && Date.now() - kept.at < 600_000) return kept.got;
  const got = fetch(`/api/index/candles?symbol=${encodeURIComponent(market.replace(/^index:/, ''))}&interval=1d&limit=2000`, { headers: authHeaders() }).then(async (res) => {
    const rows = (await res.json().catch(() => null)) as number[][] | null;
    if (!res.ok || !Array.isArray(rows)) throw new Error('its daily closes could not be read');
    const last = lastIn(Date.now());
    return rows.map((r): Close => [new Date(r[0]!).toISOString().slice(0, 10), Number(r[4])]).filter(([d]) => d <= last);
  });
  held.set(market, { at: Date.now(), got });
  got.catch(() => held.delete(market));
  return got;
}
