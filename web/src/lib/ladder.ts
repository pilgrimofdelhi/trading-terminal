/**
 * The chart ticket's entries beyond a single order (docs/design/entries.md):
 * a breakout at a level and a scale-in ladder. Pure, as the server works them
 * (crates/engine `ladder`, the trade service's `entry`), so the ticket shows
 * the rungs, the average and the risk the server will place. Tested in
 * `ladder.test.ts`; loaded with the ticket only.
 */
import { onTick } from './order-model';

export type EntryMode = 'single' | 'breakout' | 'ladder';
export type BreakoutOn = 'touch' | 'close5m';
export type EntryValidity = 'day' | 'gtc';
export type Distribution = 'equal' | 'weighted';

export const MIN_RUNGS = 2;
export const MAX_RUNGS = 10;

/** What the ticket holds for an entry besides the single order's fields. */
export interface EntryDraft {
  mode: EntryMode;
  /** A breakout's level; null until set. */
  level: number | null;
  /** Rupees over the level the limit may pay; null: `defaultBuffer`. */
  buffer: number | null;
  on: BreakoutOn;
  validity: EntryValidity;
  /** A ladder's two ends (either way round). */
  from: number | null;
  to: number | null;
  rungs: number;
  dist: Distribution;
}

export const SINGLE: EntryDraft = { mode: 'single', level: null, buffer: null, on: 'touch', validity: 'day', from: null, to: null, rungs: 5, dist: 'equal' };

/** `entry` on `POST /api/trade/orders`. */
export type EntrySpec = { type: 'breakout'; level: number; buffer: number; on: BreakoutOn; validity: EntryValidity } | { type: 'ladder'; from: number; to: number; rungs: number; distribution: Distribution };

// ---------------------------------------------------------------- breakout

/** The buffer when none is typed: three ticks or 0.1% of the level, the larger, on the tick (as the server). */
export const defaultBuffer = (level: number, tick = 0.05): number => onTick(Math.max(3 * tick, level * 0.001), tick, 'up');

/** The buffer in use. */
export const bufferOf = (d: Pick<EntryDraft, 'level' | 'buffer'>, tick = 0.05): number => d.buffer ?? (d.level !== null && d.level > 0 ? defaultBuffer(d.level, tick) : 0);

/** The most a breakout's buy pays: the level and the buffer, on the tick up; null without a level. */
export function breakoutLimit(d: Pick<EntryDraft, 'level' | 'buffer'>, tick = 0.05): number | null {
  if (d.level === null || !(d.level > 0)) return null;
  return onTick(d.level + bufferOf(d, tick), tick, 'up');
}

/** A breakout seeded from the price: a level half a percent above it, on the tick up. */
export const levelAbove = (last: number, tick = 0.05): number => (last >= 100 ? Math.ceil(last * 1.005) : onTick(last * 1.005, tick, 'up'));

// ---------------------------------------------------------------- ladder

export interface Rung {
  price: number;
  qty: number;
}
export interface LadderPlan {
  /** Top (the first to fill on a fall) first. */
  rungs: Rung[];
  /** The average price if every rung fills. */
  avg: number;
  warnings: string[];
}

const nearTick = (x: number, tick: number): number => (tick > 0 ? Math.round(Math.round(x / tick) * tick * 1e6) / 1e6 : x);

/**
 * `qty` shares (whole lots) in `n` limit buys evenly spaced from `a` to `b`:
 * every rung at least one lot, the rest equal or weighted toward the lower
 * prices (the k-th from the top weighs k), the largest remainders first (the
 * lower price on a tie). Too few lots, or the prices too few ticks apart: fewer
 * rungs, with a warning. As crates/engine `ladder::ladder`, to the paisa.
 */
export function ladderOf(a: number | null, b: number | null, n: number, qty: number, dist: Distribution, lot = 1, tick = 0.05): LadderPlan | { error: string } {
  if (a === null || b === null || !(a > 0) || !(b > 0)) return { error: 'A ladder needs two prices' };
  if (!(n >= MIN_RUNGS && n <= MAX_RUNGS) || !Number.isInteger(n)) return { error: `A ladder has ${MIN_RUNGS} to ${MAX_RUNGS} rungs` };
  lot = Math.max(1, lot);
  const hi = nearTick(Math.max(a, b), tick);
  const lo = nearTick(Math.min(a, b), tick);
  if (hi - lo < Math.max(tick, 1e-9) - 1e-9) return { error: 'The ladder’s two prices must be at least a tick apart' };
  if (qty % lot !== 0) return { error: `The quantity must be whole lots of ${lot}` };
  const lots = Math.floor(qty / lot);
  if (lots < MIN_RUNGS) return { error: `A ladder needs at least ${MIN_RUNGS} lots (${MIN_RUNGS * lot} shares)` };
  const warnings: string[] = [];
  let k = n;
  if (lots < k) {
    warnings.push(`Too few shares for ${n} rungs: ${lots} rungs of ${lot}`);
    k = lots;
  }
  const fit = tick > 0 ? Math.floor((hi - lo) / tick + 1e-6) + 1 : k;
  if (fit < k) {
    warnings.push(`The prices are ${fit - 1} ticks apart: ${fit} rungs`);
    k = fit;
  }
  const step = (hi - lo) / (k - 1);
  const prices = Array.from({ length: k }, (_, i) => (i + 1 === k ? lo : nearTick(hi - step * i, tick)));
  const weights = Array.from({ length: k }, (_, i) => (dist === 'weighted' ? i + 1 : 1));
  const total = weights.reduce((s, w) => s + w, 0);
  const extra = lots - k;
  const exact = weights.map((w) => (extra * w) / total);
  const got = exact.map((x) => Math.floor(x + 1e-9));
  let left = extra - got.reduce((s, g) => s + g, 0);
  const order = [...prices.keys()].sort((i, j) => exact[j]! - got[j]! - (exact[i]! - got[i]!) || j - i);
  for (const i of order) {
    if (left === 0) break;
    got[i]!++;
    left--;
  }
  const rungs = prices.map((price, i) => ({ price, qty: (got[i]! + 1) * lot }));
  const q = rungs.reduce((s, r) => s + r.qty, 0);
  return { rungs, avg: rungs.reduce((s, r) => s + r.price * r.qty, 0) / q, warnings };
}

export const isLadder = (l: LadderPlan | { error: string }): l is LadderPlan => 'rungs' in l;

/** Rupees lost at `stop` if every rung fills. */
export const ladderRisk = (l: LadderPlan, stop: number): number => l.rungs.reduce((s, r) => s + (r.price - stop) * r.qty, 0);

/**
 * The most shares (whole lots) whose ladder loses at most `budget` at `stop`
 * if every rung fills, and at most `maxQty` — the size by risk on the average.
 */
export function ladderQty(budget: number, o: { from: number | null; to: number | null; rungs: number; dist: Distribution; stop: number | null; lot?: number; tick?: number; maxQty?: number }): number {
  const lot = Math.max(1, o.lot ?? 1);
  const tick = o.tick ?? 0.05;
  if (o.stop === null || o.from === null || o.to === null || !(budget > 0)) return 0;
  // The weights' average price is the guess; whole lots and the rounding are then checked down.
  const probe = ladderOf(o.from, o.to, o.rungs, o.rungs * 100 * lot, o.dist, lot, tick);
  if (!isLadder(probe) || !(probe.avg > o.stop) || Math.min(o.from, o.to) <= o.stop) return 0;
  let q = Math.floor(budget / (probe.avg - o.stop) / lot) * lot;
  if (o.maxQty !== undefined) q = Math.min(q, Math.floor(o.maxQty / lot) * lot);
  for (; q >= MIN_RUNGS * lot; q -= lot) {
    const l = ladderOf(o.from, o.to, o.rungs, q, o.dist, lot, tick);
    if (isLadder(l) && ladderRisk(l, o.stop) <= budget + 1e-6) return q;
  }
  return 0;
}

const r2 = (v: number) => v.toLocaleString('en-IN', { minimumFractionDigits: 2, maximumFractionDigits: 2 });
const r0 = (v: number) => v.toLocaleString('en-IN', { maximumFractionDigits: 0 });
/** A price shown short: no paise when whole (1,520), else two decimals (1,519.65). */
const short = (v: number) => (Math.abs(v - Math.round(v)) < 1e-9 ? r0(v) : r2(v));

/** The ladder in a line: `5 buys ₹1,520–1,480 · avg ₹1,500 · 118 sh`. */
export function ladderWords(l: LadderPlan): string {
  const q = l.rungs.reduce((s, r) => s + r.qty, 0);
  return `${l.rungs.length} buys ₹${short(l.rungs[0]!.price)}–${short(l.rungs.at(-1)!.price)} · avg ₹${short(Math.round(l.avg * 100) / 100)} · ${q} sh`;
}

// ---------------------------------------------------------------- the ticket's words and checks

/** What is wrong with the entry, in the words the ticket shows under its field; null when it can go. */
export function entryProblem(d: EntryDraft, o: { last: number | null; stop: number | null; target: number | null; product: string; qty: number; lot?: number; tick?: number; side: 'buy' | 'sell'; paper: boolean }): string | null {
  if (d.mode === 'single') return null;
  if (o.side !== 'buy' || !o.paper) return 'Breakouts and ladders are paper buys';
  const tick = o.tick ?? 0.05;
  if (d.mode === 'breakout') {
    if (d.level === null || !(d.level > 0)) return 'Enter the breakout level';
    const buf = bufferOf(d, tick);
    if (!(buf >= 0) || buf > d.level * 0.02 + 1e-9) return 'The buffer must be from 0 to 2% of the level';
    if (d.on === 'touch' && o.last !== null && o.last >= d.level - 1e-9) return 'The price is already above the level: buy on a 5-min close, or with a limit';
    if (d.validity === 'gtc' && o.product === 'intraday') return 'Until cancelled is for CNC or MTF: an intraday breakout ends with the day';
    return null;
  }
  if (o.product === 'delivery') return 'A ladder needs MIS or MTF, with a stop-loss';
  const l = ladderOf(d.from, d.to, d.rungs, o.qty, d.dist, o.lot ?? 1, tick);
  if (!isLadder(l)) return o.qty > 0 ? l.error : null;
  const bottom = l.rungs.at(-1)!.price;
  const top = l.rungs[0]!.price;
  if (o.stop !== null && o.stop >= bottom) return `The stop-loss must be below the ladder’s lowest buy (${r2(bottom)})`;
  if (o.target !== null && o.target <= top) return `The target must be above the ladder’s top buy (${r2(top)})`;
  return null;
}

/** The place button's words for an entry, as short as a single order's: `Buy 118 RELIANCE · above ₹1,520.00`. */
export function entryGoLabel(d: EntryDraft, qty: number, symbol: string, l: LadderPlan | null): string {
  if (d.mode === 'breakout') return `Buy ${qty} ${symbol} · above ₹${d.level !== null ? r2(d.level) : '–'}`;
  return `Buy ${qty} ${symbol} · ${l ? `${l.rungs.length}-rung ladder` : 'ladder'}`;
}

const PRODUCT = { intraday: 'Intraday', delivery: 'Delivery', mtf: 'MTF' } as Record<string, string>;

/** The review's sentence for an entry: how it buys, the product and how long it waits, the stop and the target. */
export function entrySentence(d: EntryDraft, o: { qty: number; symbol: string; product: string; stop: number | null; target: number | null; tick?: number; l: LadderPlan | null }): string {
  const product = PRODUCT[o.product] ?? o.product;
  const parts: string[] = [];
  if (d.mode === 'breakout') {
    const limit = breakoutLimit(d, o.tick);
    const lim = limit !== null ? `₹${r2(limit)}` : '–';
    const lvl = d.level !== null ? `₹${r2(d.level)}` : '–';
    parts.push(d.on === 'touch' ? `Buy ${o.qty} ${o.symbol} on a breakout above ${lvl}: a stop-limit, trigger ${lvl}, limit ${lim}` : `Buy ${o.qty} ${o.symbol} once a 5-min bar closes above ${lvl}: then a limit at ${lim}`);
    parts.push(`${product} · ${d.validity === 'gtc' ? 'until cancelled' : 'today'}`);
    if (o.stop !== null) parts.push(`stop-loss ₹${r2(o.stop)}`);
  } else if (o.l) {
    const l = o.l;
    parts.push(`Buy ${o.qty} ${o.symbol} in ${l.rungs.length} limit buys ₹${r2(l.rungs[0]!.price)}–₹${r2(l.rungs.at(-1)!.price)} (${d.dist === 'weighted' ? 'more lower' : 'equal'}), avg ₹${r2(l.avg)} if all fill`);
    parts.push(`${product} · today`);
    if (o.stop !== null) parts.push(`one stop-loss ₹${r2(o.stop)} on the shares filled`);
  }
  if (o.target !== null) parts.push(`target ₹${r2(o.target)}`);
  return parts.join(' · ');
}

/** The entry as the server takes it; null for a single order or one not ready. */
export function entrySpecOf(d: EntryDraft, tick = 0.05): EntrySpec | null {
  if (d.mode === 'breakout' && d.level !== null && d.level > 0) return { type: 'breakout', level: d.level, buffer: bufferOf(d, tick), on: d.on, validity: d.validity };
  if (d.mode === 'ladder' && d.from !== null && d.to !== null) return { type: 'ladder', from: Math.max(d.from, d.to), to: Math.min(d.from, d.to), rungs: d.rungs, distribution: d.dist };
  return null;
}

/** A ladder seeded from the price: from the price to 2% under it, in whole rupees from ₹100 (round levels read faster). */
export function ladderAround(last: number, tick = 0.05): { from: number; to: number } {
  const at = (v: number) => (last >= 100 ? Math.floor(v) : onTick(v, tick, 'down'));
  return { from: at(last), to: at(last * 0.98) };
}
