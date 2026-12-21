/**
 * The chart ticket's entries beyond a single order (docs/design/entries.md):
 * a breakout at a level and a scale-in ladder of independent rungs (each a
 * limit buy with its own stop and optional target, from its own buy). Pure,
 * as the server works them (crates/engine `ladder`, the trade service's
 * `entry`), so the ticket shows the rungs, the stops and the risk the server
 * will place, to the paisa. Tested in `ladder.test.ts`; loaded with the ticket only.
 */
import { onTick } from './order-model';
import { splitLots, tiltWeights, tiltWords } from './ticket-sliders';

export type EntryMode = 'single' | 'breakout' | 'ladder';
export type BreakoutOn = 'touch' | 'close5m';
export type EntryValidity = 'day' | 'gtc';
export type Distribution = 'equal' | 'weighted';

export const MIN_RUNGS = 2;
export const MAX_RUNGS = 20;

/** How the rungs are typed: a start, a gap and a count (the default), or two ends and a count. */
export type LadderInput = 'gap' | 'range';
/** A gap or a rung's offset: a percent of the price, or rupees. */
export type GapUnit = 'pct' | 'rs';
/** Each rung's stop or target: a percent or rupees from its own buy, or one price for all. */
export type LevelMode = 'pct' | 'rs' | 'same';
export interface RungLevel {
  mode: LevelMode;
  value: number;
}
/** A rung edited by hand in the list (Same qty off): its price, its shares, or both. */
export interface RungEdit {
  price?: number;
  qty?: number;
}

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
  /** The rungs: the count for either input. */
  rungs: number;
  dist: Distribution;
  /** The split between the legs (lib/ticket-sliders): 0 even (or `dist`), above 0 more at the lower prices, below more at the top. */
  tilt: number;
  input: LadderInput;
  /** The gap input: the top rung, and how far apart the rungs go down. */
  start: number | null;
  gap: number;
  gapUnit: GapUnit;
  /** One quantity for every rung (`rungQty`), or a list edited rung by rung (`edits`, by index). */
  sameQty: boolean;
  rungQty: number | null;
  edits: RungEdit[];
  /** Each rung's stop: default 1% under its own buy. */
  stopMode: LevelMode;
  stopValue: number | null;
  /** Each rung's target, or none. */
  targetMode: LevelMode | 'none';
  targetValue: number | null;
}

export const SINGLE: EntryDraft = {
  mode: 'single',
  level: null,
  buffer: null,
  on: 'touch',
  validity: 'day',
  from: null,
  to: null,
  rungs: 10,
  dist: 'equal',
  tilt: 0,
  input: 'gap',
  start: null,
  gap: 0.1,
  gapUnit: 'pct',
  sameQty: true,
  rungQty: null,
  edits: [],
  stopMode: 'pct',
  stopValue: 1,
  targetMode: 'none',
  targetValue: null,
};

/** `entry` on `POST /api/trade/orders`: a breakout, or a ladder by levels, by a gap or by its ends, with each rung's stop and target. */
export type EntrySpec =
  | { type: 'breakout'; level: number; buffer: number; on: BreakoutOn; validity: EntryValidity }
  | {
    type: 'ladder';
    from?: number;
    to?: number;
    rungs?: number;
    distribution?: Distribution;
    start?: number;
    gap?: number;
    gapUnit?: GapUnit;
    count?: number;
    qtys?: number[];
    levels?: Rung[];
    rungStop: RungLevel;
    rungTarget?: RungLevel;
  };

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
export function ladderOf(a: number | null, b: number | null, n: number, qty: number, dist: Distribution, lot = 1, tick = 0.05, tilt = 0): LadderPlan | { error: string } {
  if (a === null || b === null || !(a > 0) || !(b > 0)) return { error: 'A ladder needs two prices' };
  if (!(n >= MIN_RUNGS && n <= MAX_RUNGS) || !Number.isInteger(n)) return { error: `A ladder has ${MIN_RUNGS} to ${MAX_RUNGS} legs` };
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
    warnings.push(`Too few shares for ${n} legs: ${lots} legs of ${lot}`);
    k = lots;
  }
  const fit = tick > 0 ? Math.floor((hi - lo) / tick + 1e-6) + 1 : k;
  if (fit < k) {
    warnings.push(`The prices are ${fit - 1} ticks apart: ${fit} legs`);
    k = fit;
  }
  const step = (hi - lo) / (k - 1);
  const prices = Array.from({ length: k }, (_, i) => (i + 1 === k ? lo : nearTick(hi - step * i, tick)));
  // A split slid off even (the ticket's tilt): its ramp; else equal, or the k-th from the top weighing k.
  const weights = tilt ? tiltWeights(k, tilt) : Array.from({ length: k }, (_, i) => (dist === 'weighted' ? i + 1 : 1));
  const got = splitLots(lots, weights);
  const rungs = prices.map((price, i) => ({ price, qty: got[i]! * lot }));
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

// ---------------------------------------------------------------- the gap input and each rung's own stop and target

/** As crates/engine price `floor_tick` / `ceil_tick`: the tick at or under (over) `x`, float dust cleaned. */
const clean = (x: number) => Math.round(x * 1e6) / 1e6;
export const floorTick = (x: number, tick: number): number => (tick > 0 ? clean(Math.floor(x / tick + 1e-7) * tick) : clean(x));
export const ceilTick = (x: number, tick: number): number => (tick > 0 ? clean(Math.ceil(x / tick - 1e-7) * tick) : clean(x));

/**
 * `count` buys going down from `start`, `gap` apart: rung i (0 the top) at
 * `start × (1 − i × gap / 100)` for a percent gap, `start − i × gap` for
 * rupees, on the nearest tick. Rungs the tick puts on the price above are
 * merged, with a warning. As crates/engine `ladder::gap_prices`, to the paisa.
 */
export function gapPrices(start: number | null, gap: number, unit: GapUnit, count: number, tick = 0.05): { prices: number[]; warnings: string[] } | { error: string } {
  if (start === null || !(start > 0)) return { error: 'A ladder needs its start price' };
  if (!(count >= MIN_RUNGS && count <= MAX_RUNGS) || !Number.isInteger(count)) return { error: `A ladder has ${MIN_RUNGS} to ${MAX_RUNGS} legs` };
  if (!(gap > 0) || !Number.isFinite(gap)) return { error: 'The gap between legs must be above zero' };
  const prices: number[] = [];
  for (let i = 0; i < count; i++) {
    const raw = unit === 'pct' ? start * (1 - (i * gap) / 100) : start - i * gap;
    const p = nearTick(raw, tick);
    if (!(p > 0)) return { error: 'The gap is too wide: the lowest leg would be at or under zero' };
    const prev = prices.at(-1);
    if (prev === undefined || Math.abs(prev - p) > 1e-9) prices.push(p);
  }
  if (prices.length < MIN_RUNGS) return { error: 'The gap is under a tick: every leg is the same price' };
  return { prices, warnings: prices.length < count ? [`Legs closer than a tick merged: ${prices.length} legs`] : [] };
}

/** The rungs as given, top first: whole lots, at least one each, on the tick, all at different prices (crates/engine `ladder::from_levels`). */
export function fromLevels(levels: readonly Rung[], lot = 1, tick = 0.05): LadderPlan | { error: string } {
  lot = Math.max(1, lot);
  if (levels.length < MIN_RUNGS || levels.length > MAX_RUNGS) return { error: `A ladder has ${MIN_RUNGS} to ${MAX_RUNGS} legs` };
  const rungs: Rung[] = [];
  for (const r of levels) {
    if (!(r.price > 0) || !Number.isFinite(r.price)) return { error: 'Every leg needs a price' };
    if (!(r.qty > 0) || r.qty % lot !== 0) return { error: `Every leg needs whole lots of ${lot}` };
    rungs.push({ price: nearTick(r.price, tick), qty: r.qty });
  }
  rungs.sort((a, b) => b.price - a.price);
  if (rungs.some((r, i) => i > 0 && Math.abs(rungs[i - 1]!.price - r.price) < 1e-9)) return { error: 'Two legs are at the same price' };
  const q = rungs.reduce((a, r) => a + r.qty, 0);
  return { rungs, avg: rungs.reduce((a, r) => a + r.price * r.qty, 0) / q, warnings: [] };
}

/** A rung's stop: a percent or rupees under its own buy, or the one price, on the tick down (crates/engine `rung_stop`). */
export function rungStop(price: number, l: RungLevel, tick = 0.05): number {
  if (l.mode === 'pct') return floorTick(price * (1 - l.value / 100), tick);
  if (l.mode === 'rs') return floorTick(price - l.value, tick);
  return floorTick(l.value, tick);
}

/** A rung's target: a percent or rupees over its own buy, or the one price, on the tick up (crates/engine `rung_target`). */
export function rungTarget(price: number, l: RungLevel, tick = 0.05): number {
  if (l.mode === 'pct') return ceilTick(price * (1 + l.value / 100), tick);
  if (l.mode === 'rs') return ceilTick(price + l.value, tick);
  return ceilTick(l.value, tick);
}

export interface RungExit {
  stop: number;
  target: number | null;
}

/** Each rung's own stop and target from its limit price, fixed at placing (crates/engine `ladder::exits`, the same refusals). */
export function exitsOf(l: LadderPlan, stop: RungLevel, target: RungLevel | null, tick = 0.05): RungExit[] | { error: string } {
  if (!(stop.value > 0) || !Number.isFinite(stop.value) || (stop.mode === 'pct' && stop.value >= 100)) return { error: 'The stop must be above zero (a percent under 100)' };
  if (target && (!(target.value > 0) || !Number.isFinite(target.value))) return { error: 'The target must be above zero' };
  const out: RungExit[] = [];
  for (const [i, r] of l.rungs.entries()) {
    const s = rungStop(r.price, stop, tick);
    if (!(s > 0)) return { error: 'A leg’s stop must be above zero' };
    if (s >= r.price - 1e-9) return { error: `Leg ${i + 1}’s stop (${s.toFixed(2)}) must be below its buy (${r.price.toFixed(2)})` };
    const t = target ? rungTarget(r.price, target, tick) : null;
    if (t !== null && t <= r.price + 1e-9) return { error: `Leg ${i + 1}’s target (${t.toFixed(2)}) must be above its buy (${r.price.toFixed(2)})` };
    out.push({ stop: s, target: t });
  }
  return out;
}

export const isExits = (e: RungExit[] | { error: string }): e is RungExit[] => Array.isArray(e);

/** Rupees lost if every rung fills and every rung's own stop is hit: Σ qty × (buy − stop). */
export const riskEach = (l: LadderPlan, exits: readonly RungExit[]): number => l.rungs.reduce((a, r, i) => a + (r.price - (exits[i]?.stop ?? r.price)) * r.qty, 0);

/** Rupees made if every rung fills and sells at its own target (0 without targets). */
export const rewardEach = (l: LadderPlan, exits: readonly RungExit[]): number => l.rungs.reduce((a, r, i) => a + (exits[i]?.target !== null && exits[i]?.target !== undefined ? (exits[i]!.target! - r.price) * r.qty : 0), 0);

/** The draft's rung stop, and its target (null: none). */
export const stopLevelOf = (d: Pick<EntryDraft, 'stopMode' | 'stopValue'>): RungLevel | null => (d.stopValue !== null && d.stopValue > 0 ? { mode: d.stopMode, value: d.stopValue } : null);
export const targetLevelOf = (d: Pick<EntryDraft, 'targetMode' | 'targetValue'>): RungLevel | null => (d.targetMode !== 'none' && d.targetValue !== null && d.targetValue > 0 ? { mode: d.targetMode, value: d.targetValue } : null);

/** The gap input's generated prices, or the error. */
export const gapOf = (d: Pick<EntryDraft, 'start' | 'gap' | 'gapUnit' | 'rungs'>, tick = 0.05) => gapPrices(d.start, d.gap, d.gapUnit, d.rungs, tick);

/** Whether the list was edited at a price (then sent as `levels`). */
const pricesEdited = (d: Pick<EntryDraft, 'sameQty' | 'edits'>): boolean => !d.sameQty && d.edits.some((e) => e?.price !== undefined);

/**
 * The draft's ladder: the gap input's rungs, each `rungQty` shares (or, with
 * Same qty off, as edited rung by rung); or the two ends' rungs over `total`
 * shares. As the server makes it from what `entrySpecOf` sends.
 */
export function draftLadder(d: EntryDraft, total: number, lot = 1, tick = 0.05): LadderPlan | { error: string } {
  if (d.input === 'range') return ladderOf(d.from, d.to, d.rungs, total, d.dist, lot, tick, d.tilt);
  const g = gapOf(d, tick);
  if ('error' in g) return g;
  const each = d.rungQty ?? 0;
  // Same qty with the split slid off even: the legs' shares in all (each × legs) split by it.
  const split = d.sameQty && d.tilt ? tiltedQtys(each, g.prices.length, d.tilt, lot) : null;
  const levels = g.prices.map((price, i) => {
    const e = d.sameQty ? undefined : d.edits[i];
    return { price: e?.price ?? price, qty: e?.qty ?? split?.[i] ?? each };
  });
  if (levels.some((r) => !(r.qty > 0))) return { error: d.sameQty ? 'Enter the shares per leg' : 'Every leg needs its shares' };
  const l = fromLevels(levels, lot, tick);
  return isLadder(l) ? { ...l, warnings: g.warnings } : l;
}

/** `each` shares a leg on average (whole lots) over `n` legs, split by the tilt: the legs' shares, the top first. */
export function tiltedQtys(each: number, n: number, tilt: number, lot = 1): number[] {
  const l = Math.max(1, lot);
  return splitLots(Math.floor(each / l) * n, tiltWeights(n, tilt)).map((x) => x * l);
}

/**
 * The most shares per rung (whole lots) whose ladder, every rung filled and
 * stopped out at its own stop, loses at most `budget`, and at most `maxNotional` in value.
 */
export function gapQty(budget: number, d: EntryDraft, o: { lot?: number; tick?: number; maxNotional?: number } = {}): number {
  const lot = Math.max(1, o.lot ?? 1);
  const tick = o.tick ?? 0.05;
  const g = gapOf(d, tick);
  const stop = stopLevelOf(d);
  if ('error' in g || !stop || !(budget > 0)) return 0;
  const one = fromLevels(g.prices.map((price) => ({ price, qty: lot })), lot, tick);
  if (!isLadder(one)) return 0;
  const ex = exitsOf(one, stop, null, tick);
  if (!isExits(ex)) return 0;
  const perLot = riskEach(one, ex);
  if (!(perLot > 0)) return 0;
  let lots = Math.floor(budget / perLot + 1e-9);
  if (o.maxNotional !== undefined) lots = Math.min(lots, Math.floor(o.maxNotional / one.rungs.reduce((a, r) => a + r.price * lot, 0) + 1e-9));
  if (!d.tilt) return Math.max(0, lots) * lot;
  // Split off even, the legs' risks differ: the average checked down until the split fits the budget and the cap.
  for (; lots > 0; lots--) {
    const qtys = tiltedQtys(lots * lot, one.rungs.length, d.tilt, lot);
    const l = fromLevels(one.rungs.map((r, i) => ({ price: r.price, qty: qtys[i]! })), lot, tick);
    if (!isLadder(l)) continue;
    const e = exitsOf(l, stop, null, tick);
    if (!isExits(e) || riskEach(l, e) > budget + 1e-6) continue;
    if (o.maxNotional !== undefined && l.rungs.reduce((a, r) => a + r.price * r.qty, 0) > o.maxNotional + 1e-6) continue;
    return lots * lot;
  }
  return 0;
}

/**
 * The ends' input sized by risk: the most shares in all (whole lots) whose
 * ladder, every rung filled and stopped out at its own stop, loses at most
 * `budget`, and at most `maxQty`.
 */
export function rangeQty(budget: number, d: EntryDraft, o: { lot?: number; tick?: number; maxQty?: number } = {}): number {
  const lot = Math.max(1, o.lot ?? 1);
  const tick = o.tick ?? 0.05;
  const stop = stopLevelOf(d);
  if (!stop || d.from === null || d.to === null || !(budget > 0)) return 0;
  const riskOf = (q: number): number | null => {
    const l = ladderOf(d.from, d.to, d.rungs, q, d.dist, lot, tick, d.tilt);
    if (!isLadder(l)) return null;
    const ex = exitsOf(l, stop, null, tick);
    return isExits(ex) ? riskEach(l, ex) : null;
  };
  const probeQ = d.rungs * 100 * lot;
  const probe = riskOf(probeQ);
  if (probe === null || !(probe > 0)) return 0;
  let q = Math.floor(budget / (probe / probeQ) / lot) * lot;
  if (o.maxQty !== undefined) q = Math.min(q, Math.floor(o.maxQty / lot) * lot);
  for (; q >= MIN_RUNGS * lot; q -= lot) {
    const r = riskOf(q);
    if (r !== null && r <= budget + 1e-6) return q;
  }
  return 0;
}

/** The gap in words: `0.1% apart`, `₹1.50 apart`. */
const gapWords = (d: Pick<EntryDraft, 'gap' | 'gapUnit'>): string => (d.gapUnit === 'pct' ? `${+d.gap.toFixed(3)}% apart` : `₹${short(d.gap)} apart`);

/** The ladder in a line: `10 buys ₹1,500 → ₹1,486.50 · 0.1% apart · 500 sh · risk ₹3,750`. */
export function ladderLine(l: LadderPlan, d: EntryDraft, exits: readonly RungExit[] | null): string {
  const q = l.rungs.reduce((s, r) => s + r.qty, 0);
  const how = d.input === 'gap' && !pricesEdited(d) ? gapWords(d) : `avg ₹${short(Math.round(l.avg * 100) / 100)}`;
  const risk = exits ? ` · risk ₹${r0(riskEach(l, exits))}` : '';
  return `${l.rungs.length} buys ₹${short(l.rungs[0]!.price)} → ₹${short(l.rungs.at(-1)!.price)} · ${how} · ${q.toLocaleString('en-IN')} sh${risk}`;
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
    // It buys at or above the level: the stop goes under the level (as the server).
    if (o.stop !== null && o.stop >= d.level - 1e-9) return `The stop-loss (${o.stop.toFixed(2)}) must be below the breakout level (${d.level.toFixed(2)}): the buy fills at or above the level`;
    return null;
  }
  if (o.product === 'delivery') return 'A ladder needs MIS or MTF, with a stop-loss';
  const l = draftLadder(d, o.qty, o.lot ?? 1, tick);
  if (!isLadder(l)) return d.input === 'gap' || o.qty > 0 ? l.error : null;
  const stop = stopLevelOf(d);
  if (!stop) return 'Enter each leg’s stop-loss';
  if (d.targetMode !== 'none' && !targetLevelOf(d)) return 'Enter each leg’s target, or pick no target';
  const ex = exitsOf(l, stop, targetLevelOf(d), tick);
  if (!isExits(ex)) return ex.error;
  return o.last !== null ? marketableProblem(l, ex, o.last) : null;
}

/**
 * A rung at or over the last price buys now, at about the last price: its stop
 * must be under the last price too, or it is stopped out as it fills (crates/engine
 * `ladder::check_marketable`, the same words). Null when every rung's stop is fine.
 */
export function marketableProblem(l: LadderPlan, exits: readonly RungExit[], last: number): string | null {
  for (const [i, r] of l.rungs.entries()) {
    const s = exits[i]?.stop;
    if (s !== undefined && r.price >= last - 1e-9 && s >= last - 1e-9) return `Leg ${i + 1} (${r.price.toFixed(2)}) is at or above the last price (${last.toFixed(2)}), so it buys now at about ${last.toFixed(2)}: its stop (${s.toFixed(2)}) must be below that`;
  }
  return null;
}

/** The place button's words for an entry, as short as a single order's: `Buy 118 RELIANCE · above ₹1,520.00`. */
export function entryGoLabel(d: EntryDraft, qty: number, symbol: string, l: LadderPlan | null): string {
  if (d.mode === 'breakout') return `Buy ${qty} ${symbol} · above ₹${d.level !== null ? r2(d.level) : '–'}`;
  return `Buy ${qty} ${symbol} · ${l ? `${l.rungs.length}-leg ladder` : 'ladder'}`;
}

const PRODUCT = { intraday: 'Intraday', delivery: 'Delivery', mtf: 'MTF' } as Record<string, string>;

const levelWords = (l: RungLevel, under: boolean): string => (l.mode === 'pct' ? `${+l.value.toFixed(3)}% ${under ? 'under' : 'over'} its buy` : l.mode === 'rs' ? `₹${r2(l.value)} ${under ? 'under' : 'over'} its buy` : `₹${r2(l.value)}`);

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
    const how = d.input === 'gap' ? (pricesEdited(d) ? 'as listed' : `${gapWords(d)}${d.sameQty && d.tilt ? `, ${tiltWords(d.tilt)}` : ''}`) : d.tilt ? tiltWords(d.tilt) : d.dist === 'weighted' ? 'more lower' : 'equal';
    parts.push(`Buy ${o.qty} ${o.symbol} in ${l.rungs.length} independent limit buys ₹${r2(l.rungs[0]!.price)} → ₹${r2(l.rungs.at(-1)!.price)} (${how})`);
    parts.push(`${product} · today`);
    const stop = stopLevelOf(d);
    const target = targetLevelOf(d);
    if (stop) parts.push(`each leg’s own stop-loss ${levelWords(stop, true)}`);
    parts.push(target ? `its own target ${levelWords(target, false)}` : 'no target');
    return parts.join(' · ');
  }
  if (o.target !== null) parts.push(`target ₹${r2(o.target)}`);
  return parts.join(' · ');
}

/** The entry as the server takes it; null for a single order or one not ready. */
export function entrySpecOf(d: EntryDraft, tick = 0.05, lot = 1, total = 0): EntrySpec | null {
  if (d.mode === 'breakout' && d.level !== null && d.level > 0) return { type: 'breakout', level: d.level, buffer: bufferOf(d, tick), on: d.on, validity: d.validity };
  if (d.mode !== 'ladder') return null;
  const rungStop = stopLevelOf(d);
  if (!rungStop) return null;
  const target = targetLevelOf(d);
  const exits = target ? { rungStop, rungTarget: target } : { rungStop };
  if (d.input === 'range') {
    if (d.from === null || d.to === null) return null;
    const ends = { type: 'ladder' as const, from: Math.max(d.from, d.to), to: Math.min(d.from, d.to), rungs: d.rungs, distribution: d.dist };
    // Split off even: each leg's shares as worked out here (the server spaces the prices, and takes the shares).
    if (d.tilt) {
      const l = ladderOf(d.from, d.to, d.rungs, total, d.dist, lot, tick, d.tilt);
      return isLadder(l) ? { ...ends, qtys: l.rungs.map((r) => r.qty), ...exits } : null;
    }
    return { type: 'ladder', from: Math.max(d.from, d.to), to: Math.min(d.from, d.to), rungs: d.rungs, distribution: d.dist, ...exits };
  }
  const l = draftLadder(d, 0, lot, tick);
  if (!isLadder(l) || d.start === null) return null;
  // A price edited in the list: the rungs as listed. Else the gap, and the shares rung by rung.
  if (pricesEdited(d)) return { type: 'ladder', levels: l.rungs.map((r) => ({ price: r.price, qty: r.qty })), ...exits };
  return { type: 'ladder', start: d.start, gap: d.gap, gapUnit: d.gapUnit, count: d.rungs, qtys: l.rungs.map((r) => r.qty), ...exits };
}

/** A ladder seeded from the price: from the price to 2% under it, in whole rupees from ₹100 (round levels read faster). */
export function ladderAround(last: number, tick = 0.05): { from: number; to: number } {
  const at = (v: number) => (last >= 100 ? Math.floor(v) : onTick(v, tick, 'down'));
  return { from: at(last), to: at(last * 0.98) };
}
