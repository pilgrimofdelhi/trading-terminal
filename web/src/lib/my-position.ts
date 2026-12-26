/**
 * "My position": what the reader really holds of a stock, for its chart — the
 * average it cost, a stop they plan, the buys still held, and what buying more
 * would do. Pure; lib/my-position-live reads the brokers and keeps it fresh.
 *
 * Real holdings are only read. Nothing here, or anywhere it is used, places,
 * changes or suggests an order: a stop is a line on a chart and, if asked for,
 * a price alert.
 *
 * Two brokers' shares are one position, each named: the Zerodha tradebook's open
 * lots (lib/trade-analytics: first in, first out, adjusted for splits) and what
 * the Dhan account says it holds. They are different accounts, so they add up;
 * neither is counted from two places.
 */
import type { ShownTrades } from '../app/ui';
import type { Doubt, OpenRound } from './trade-analytics';

type Shape = ShownTrades['parts'][number];
type Look = Record<string, string | undefined>;

/** Chart settings' keys (Chart settings → My trades), kept with the chart's look: `1` or `0`. */
export const MINE = { on: 'mine', avg: 'mineAvg', stop: 'mineStop', buys: 'mineBuys', bar: 'mineBar', hide: 'mineHide', pics: 'minePics' } as const;
/** What each is until set: shown, without the buys; amounts seen on screen, nothing in pictures. */
export const MINE_DEFAULTS: Record<string, string> = { [MINE.on]: '1', [MINE.avg]: '1', [MINE.stop]: '1', [MINE.buys]: '0', [MINE.bar]: '1', [MINE.hide]: '0', [MINE.pics]: '0' };
export const mineOn = (look: Look, key: string): boolean => (look[key] ?? MINE_DEFAULTS[key]) === '1';

export interface Part {
  broker: 'Zerodha' | 'Dhan';
  qty: number;
  cost: number;
}

export interface MyPosition {
  parts: Part[];
  qty: number;
  cost: number;
  avg: number;
  /** The first buy's day, where the tradebook has it. */
  since: string | null;
  lots: { date: string; qty: number; price: number }[];
}

/** Why shares of the tradebook are not in the position. */
const DOUBT: Record<Doubt, string> = {
  action: 'a rights issue or demerger moved the price while you held it, so its cost is not certain',
  jump: 'its price fell by almost half or more in a day with no split recorded, so its cost is not certain',
  unknown: 'its cost is not certain',
};

/** What a broker's holding brings to it. */
export interface Held {
  qty: number;
  avg: number;
}

/** The two brokers' shares of one stock together; `why` where the tradebook's are left out. */
export function positionOf(open: OpenRound | null, dhan: Held | null): { position: MyPosition | null; why: string | null } {
  const parts: Part[] = [];
  let [since, lots, why]: [string | null, MyPosition['lots'], string | null] = [null, [], null];
  if (open && open.qty > 0) {
    if (open.parked) why = 'it is cash parked in a fund';
    else if (open.doubt) why = DOUBT[open.doubt];
    else {
      parts.push({ broker: 'Zerodha', qty: open.qty, cost: open.cost });
      [since, lots] = [open.entry, open.lots];
    }
  }
  if (dhan && dhan.qty > 0 && dhan.avg > 0) parts.push({ broker: 'Dhan', qty: dhan.qty, cost: dhan.qty * dhan.avg });
  const [qty, cost] = [parts.reduce((a, p) => a + p.qty, 0), parts.reduce((a, p) => a + p.cost, 0)];
  return { position: qty > 0 && cost > 0 ? { parts, qty, cost, avg: cost / qty, since, lots } : null, why };
}

export interface Gain {
  rs: number;
  pct: number;
}
export const gainOf = (p: Pick<MyPosition, 'qty' | 'cost' | 'avg'>, price: number): Gain => ({ rs: price * p.qty - p.cost, pct: (price / p.avg - 1) * 100 });

export interface StopFacts {
  /** Made or lost against the average if sold at the stop: below 0, a loss. */
  rs: number;
  fromAvg: number;
  /** From the last price; null with none. */
  fromNow: number | null;
  /** At or above the average: the stop locks something in. */
  locks: boolean;
  /** The price is at or under the stop already. */
  hit: boolean;
}
export function stopFacts(p: Pick<MyPosition, 'qty' | 'cost' | 'avg'>, stop: number, last: number | null): StopFacts {
  const g = gainOf(p, stop);
  return { rs: g.rs, fromAvg: g.pct, fromNow: last ? (stop / last - 1) * 100 : null, locks: stop >= p.avg, hit: last !== null && last <= stop };
}

export interface Added {
  shares: number;
  spent: number;
  qty: number;
  avg: number;
  cost: number;
  /** At the stop with the new size, where there is one. */
  stop: StopFacts | null;
}
/** The position with more bought at `price`: a number of shares, or as many whole ones as `rupees` buys. Null for none. `stop`: a price, or where a trailing one goes with the new average. */
export function ifAdded(p: MyPosition, by: { shares: number } | { rupees: number }, price: number, stop: number | null | ((avg: number, qty: number) => number)): Added | null {
  if (!(price > 0)) return null;
  const shares = Math.floor('shares' in by ? by.shares : by.rupees / price + 1e-9);
  if (!(shares > 0) || !Number.isFinite(shares)) return null;
  const [qty, cost] = [p.qty + shares, p.cost + shares * price];
  const after = { qty, cost, avg: cost / qty };
  const at = typeof stop === 'function' ? stop(after.avg, qty) : stop;
  return { shares, spent: shares * price, ...after, stop: at === null ? null : stopFacts(after, at, price) };
}

// ---------------------------------------------------------------- words

const inr = new Intl.NumberFormat('en-IN', { maximumFractionDigits: 0 });
export const shareCount = (v: number): string => Number(v.toFixed(2)).toLocaleString('en-IN');
export const rs = (v: number): string => `${v <= -0.5 ? '−' : v >= 0.5 ? '+' : ''}₹${inr.format(Math.abs(v))}`;
export const pc = (v: number): string => `${v <= -0.05 ? '−' : v >= 0.05 ? '+' : ''}${Math.abs(v).toFixed(1)}%`;
export const dayWords = (d: string): string => new Date(`${d}T00:00:00Z`).toLocaleDateString('en-IN', { day: 'numeric', month: 'short', year: '2-digit', timeZone: 'UTC' });

/** Said short on the chart, by its axis: the whole of it is in the strip and the stop's box. */
export function averageLabel(p: MyPosition, last: number | null, hide: boolean): string {
  const g = last === null ? null : gainOf(p, last);
  // The size of it: what was paid for the shares held.
  return ['Avg', ...(hide ? [] : [`₹${inr.format(p.cost)}`]), ...(g ? [pc(g.pct)] : [])].join(' · ');
}

export function stopLabel(p: MyPosition, stop: number, last: number | null, hide: boolean, trails?: 'trail' | 'hold'): string {
  if (trails === 'hold') return 'Trail · on hold: check it';
  const f = stopFacts(p, stop, last);
  return [trails ? 'Trail' : 'Stop', ...(hide ? [] : [rs(f.rs)]), pc(f.fromAvg), ...(f.hit ? ['price is under it'] : [])].join(' · ');
}

// ---------------------------------------------------------------- on the chart

export interface Inks {
  avg: string;
  stop: string;
  buy: string;
  /** Behind the words, so candles do not run through them; none where the page's colour is no plain one. */
  back: string;
}

/** What the trailing stop's line says when pointed at. */
const TRAIL_TIP = 'Your trailing stop for the next close. It is checked once a day on the close and rises with the highest close. If you drag it, you are asked whether to make it a fixed stop. It is a plan and never places an order.';

/** A level stands at no time; the engine asks for one all the same, and one that stays the same. */
const ANY_TIME = Date.UTC(2026, 0, 1);
const line = (price: number, label: string | null, color: string, dash: 'solid' | 'dashed' | 'dotted', width: number, back: string, act?: Record<string, string>): Shape => ({
  kind: 'horizontal',
  points: [{ time: ANY_TIME, price }],
  label,
  style: { color, width, dash, textColor: color, priceLabels: label !== null, labelRight: true, fromLast: true, ...(back ? { textBg: back } : {}), ...(act ?? {}) },
});

/**
 * The position's lines for a chart's engine, from the last candle on, so they never cross the ones before: the average,
 * picked and dragged to set a first stop; the stop, dragged to move it;
 * the buys behind them. Their colours are none of a paper order's or position's (trade/paper-lines).
 */
export function mineShapes(p: MyPosition | null, stop: number | null, last: number | null, look: Look, inks: Inks, trails?: 'trail' | 'hold'): Shape[] {
  if (!p || !mineOn(look, MINE.on)) return [];
  const hide = mineOn(look, MINE.hide);
  const out: Shape[] = [];
  if (mineOn(look, MINE.buys)) for (const l of p.lots) out.push(line(l.price, `Bought ${hide ? '' : `${shareCount(l.qty)} · `}${dayWords(l.date)}`, inks.buy, 'dotted', 1, inks.back));
  if (mineOn(look, MINE.avg)) out.push(line(p.avg, averageLabel(p, last, hide), inks.avg, 'solid', 1.5, inks.back, { live: 'mine', mine: 'avg' }));
  if (stop !== null && mineOn(look, MINE.stop)) out.push(line(stop, stopLabel(p, stop, last, hide, trails), inks.stop, 'dashed', 1.5, inks.back, { live: 'mine', mine: 'stop', grab: '1', ...(trails && { tip: TRAIL_TIP }) }));
  return out;
}
