/**
 * A stock's volatility forecast (bins/server vol.rs, `GET /api/vol?market=`,
 * the server owner's alone): how far it normally moves in a session, worked
 * out after each close. Read by the order ticket's stop hint (trade/VolHint)
 * and the info box's "Exp. move" (components/StockInfoBox): both load on
 * first use, and so does this.
 *
 * Plain words first: the maths (a HAR model of the stock's own realised
 * volatility) stays behind "How this works".
 */
import type { Fact } from './stock-info';

export interface VolRow {
  market: string;
  /** The last session worked from, and the one forecast (UTC midnight ms of the IST date). */
  day: number;
  next: number | null;
  close: number;
  /** One forecast σ of the next session's move, and of the next five's, in percent. */
  sigma1: number;
  sigma5: number;
  /** ±1σ in rupees at the last close. */
  band: number;
  /** The last session's move in percent, and it as a multiple of the forecast for it. */
  lastReturn: number | null;
  lastMove: number | null;
  /** Where today's forecast sits in the stock's own last year, 0–100. */
  percentile: number | null;
  level: 'low' | 'normal' | 'high';
  source: string;
}

const FRESH_MS = 10 * 60_000;
const held = new Map<string, { at: number; answer: Promise<VolRow | null> }>();

const num = (v: unknown): v is number => typeof v === 'number' && Number.isFinite(v);

/** A stock's forecast, read at most every ten minutes; `null` for none (signed out, not the owner, no history). */
export function volOf(market: string, headers: Record<string, string>): Promise<VolRow | null> {
  const got = held.get(market);
  if (got && Date.now() - got.at < FRESH_MS) return got.answer;
  const answer = fetch(`/api/vol?market=${encodeURIComponent(market)}`, { headers })
    .then(async (res) => {
      const r = res.ok ? ((await res.json()) as VolRow) : null;
      return r && num(r.sigma1) && r.sigma1 > 0 && num(r.close) ? r : null;
    })
    .catch(() => null);
  held.set(market, { at: Date.now(), answer });
  return answer;
}

/** What the level means, said plainly. */
export const LEVEL_WORDS: Record<VolRow['level'], string> = { low: 'calmer than usual', normal: 'usual', high: 'jumpier than usual' };

const pctText = (v: number) => `${v >= 10 ? v.toFixed(0) : v.toFixed(1)}%`;
const rs = (v: number) => (v >= 100 ? Math.round(v).toLocaleString('en-IN') : v.toFixed(2));

/** `±₹26 (1.8%)`: one normal day's move at `price`. */
export const moveText = (r: VolRow, price = r.close): string => `±₹${rs((price * r.sigma1) / 100)} (${pctText(r.sigma1)})`;

/** A stop's distance in normal days' moves, and what that means. */
export interface StopVerdict {
  times: number;
  words: string;
  tone: 'warn' | 'ok' | 'wide';
}

/** Under 1× a normal day: noise can reach it. 1–2.5×: room for a normal day. Wider: a wide stop. */
export function stopVerdict(entry: number, stop: number, r: VolRow): StopVerdict | null {
  const day = (entry * r.sigma1) / 100;
  if (!(entry > 0) || !(day > 0) || !Number.isFinite(stop)) return null;
  const times = Math.abs(entry - stop) / day;
  const x = `${times < 10 ? times.toFixed(1) : Math.round(times)}×`;
  if (times < 1) return { times, tone: 'warn', words: `Your stop is ${x} a normal day’s move: likely to be hit by noise` };
  if (times <= 2.5) return { times, tone: 'ok', words: `Your stop is ${x} a normal day’s move: reasonable` };
  return { times, tone: 'wide', words: `Your stop is ${x} a normal day’s move: wide` };
}

/** The stop `k` normal days' moves from the entry, below a buy and above a sell. */
export const suggestedStop = (entry: number, r: VolRow, k: number, side: 'buy' | 'sell'): number => entry * (1 + ((side === 'buy' ? -1 : 1) * k * r.sigma1) / 100);

/** Today's move so far as a multiple of a normal day: `null` without a price. */
export const todayTimes = (price: number | null, r: VolRow): number | null => (price && price > 0 ? Math.abs(Math.log(price / r.close)) / (r.sigma1 / 100) : null);

/** The info box's row (lib/info-fields: `Exp. move`). */
export const volFact = (r: VolRow): Fact => ({
  label: 'Exp. move',
  value: `±${pctText(r.sigma1)} · ₹${rs(r.band)}`,
  tip: `How far it normally moves in a session: about ±${pctText(r.sigma1)} (±₹${rs(r.band)}) from the last close; two days in three stay inside. Volatility now: ${LEVEL_WORDS[r.level]} for this stock. Its forecast for the next session, worked out after each close`,
});

/** The plain account under "How this works". */
export const HOW =
  'Each evening the server looks at how much this stock has moved, day by day, over the last two years (from its 5-minute bars, and from the daily high and low where those are missing), and forecasts how much it is likely to move in the next session. Busy weeks tend to be followed by busy days and quiet ones by quiet days: the forecast weighs yesterday, the last week and the last month the way this stock’s own history says works best, borrowing from other stocks where its history is short. "A normal day’s move" is one standard deviation: about two days in three move less than it. A stop inside it is often hit by ordinary noise.';
