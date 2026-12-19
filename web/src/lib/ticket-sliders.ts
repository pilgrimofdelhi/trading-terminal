/**
 * The order ticket's sliders (trade/Slider, trade/ChartTrade; docs/design/order-ticket.md v8): the pure maths behind
 * them. Risk ↔ rupees, a stop's distance in percent, rupees or normal days' moves (σ from lib/vol) ↔ its price, a
 * target in R multiples, a price around the last price on the tick, a ladder's split between its legs, the keys, and
 * the words a screen reader says. No Solid here: unit tested in ticket-sliders.test.ts.
 */
import { onTick } from './order-model';
import type { Side } from './order-model';
import { scaledQty } from './regime';

export interface Range {
  min: number;
  max: number;
  step: number;
}

/** `v` on the slider's steps from `min`, inside the range. */
export function snap(v: number, r: Range): number {
  if (!Number.isFinite(v)) return r.min;
  const n = Math.round((v - r.min) / r.step);
  const out = r.min + n * r.step;
  return round6(Math.min(r.max, Math.max(r.min, out)));
}

const round6 = (v: number): number => Math.round(v * 1e6) / 1e6;

/** Where `v` sits along the range, 0 to 100 (clamped). */
export const pctAlong = (v: number, r: Pick<Range, 'min' | 'max'>): number => (r.max > r.min ? Math.min(100, Math.max(0, ((v - r.min) / (r.max - r.min)) * 100)) : 0);

/**
 * A key on a slider: ← ↓ / → ↑ a step, Shift five, PageDown / PageUp ten, Home / End the ends; null for any other.
 */
export function sliderKey(key: string, shift: boolean, value: number, r: Range): number | null {
  const n = shift ? 5 : 1;
  let to: number;
  if (key === 'ArrowRight' || key === 'ArrowUp') to = value + n * r.step;
  else if (key === 'ArrowLeft' || key === 'ArrowDown') to = value - n * r.step;
  else if (key === 'PageUp') to = value + 10 * r.step;
  else if (key === 'PageDown') to = value - 10 * r.step;
  else if (key === 'Home') return r.min;
  else if (key === 'End') return r.max;
  else return null;
  return snap(to, r);
}

// ---------------------------------------------------------------- risk

/** Risk per trade, percent of capital: 0.10 to 2.00 in 0.05 (wider when the account's own setting is above 2). */
export function riskRange(accountPct?: number | null): Range {
  const top = accountPct && accountPct > 2 ? Math.ceil(accountPct * 2) / 2 : 2;
  return { min: 0.1, max: top, step: 0.05 };
}
export const RISK_TICKS = [0.25, 0.5, 1, 1.5, 2] as const;

/** Rupees at risk for a percent of capital. */
export const riskRs = (pct: number, capital: number): number => (capital > 0 && pct > 0 ? (capital * pct) / 100 : 0);

/**
 * What a typed figure becomes: the value taken, a message saying why it was not taken (the box shows it, and
 * nothing changes), or null for an empty box. Nothing typed is ever guessed into a bigger size: a figure that could
 * mean two things, or is out of bounds, is refused with words saying what to type.
 */
export type Typed = number | string | null;

const inrPlain = (v: number) => v.toLocaleString('en-IN', { maximumFractionDigits: 2 });

/** A figure's text without spaces and commas, its ₹ / Rs prefix, its % / × / R suffix, and the number. */
function figure(text: string): { n: number; rs: boolean; pct: boolean; x: boolean; r: boolean } | null {
  const s = text.replace(/[,\s]/g, '').toLowerCase();
  if (!s) return null;
  const rs = /^(₹|rs\.?|inr)/.test(s) || /(rs\.?|₹)$/.test(s);
  const body = s.replace(/^(₹|rs\.?|inr)/, '').replace(/(rs\.?|₹)$/, '');
  const pct = body.endsWith('%');
  const x = /[×x]$/.test(body);
  const r = body.endsWith('r');
  return { n: Number(body.replace(/[%×xr]$/, '')), rs, pct, x, r };
}

/**
 * The risk box read: a percent of capital (`0.5`, `0.5%`), or rupees only when marked (`₹5,000`, `5000 rs`), turned
 * into the percent of `capital`. A plain figure is always a percent: `5000` is refused as over the most, never read
 * as rupees. Outside the slider's range (0.10% to the account's top) it is refused, not clamped: a mistyped risk
 * never sizes up, and never lands somewhere the slider cannot show.
 */
export function parseRisk(text: string, capital: number, range: Range = riskRange()): Typed {
  const f = figure(text);
  if (!f) return null;
  if (!Number.isFinite(f.n) || !(f.n > 0) || f.x || f.r || (f.rs && f.pct)) return 'Type a percent of capital (0.5) or rupees (₹5000)';
  if (f.rs && !(capital > 0)) return 'Capital unknown: type the risk as a percent';
  const pct = f.rs ? round6((f.n / capital) * 100) : f.n;
  const what = f.rs ? `₹${inrPlain(f.n)} is ${Number(pct.toFixed(2))}% of capital, ` : `${inrPlain(f.n)}% is `;
  if (pct > range.max + 1e-9) return `${what}over the ${range.max}% most: not taken${!f.rs && f.n >= 50 ? ` (for rupees, type ₹${inrPlain(f.n)})` : ''}`;
  if (pct < range.min - 1e-9) return `${what}under the ${range.min}% least: not taken`;
  return pct;
}

/**
 * The shares after the market regime: the risk-sized quantity through lib/regime's `scaledQty`, the helper the Trade
 * Plan's confirm ticket uses, so both tickets give the same shares; unchanged without a multiplier under 1.
 */
export const regimeQty = (qty: number, multiplier: number | null): number => (multiplier !== null && multiplier < 1 ? scaledQty(qty, multiplier) : qty);

/** The risk after the market regime: the percent asked × today's multiplier (1 when scaling is off). */
export const effectiveRisk = (pct: number, multiplier: number): number => round6(pct * Math.min(1, Math.max(0, multiplier)));

// ---------------------------------------------------------------- the stop

export type StopUnit = 'pct' | 'rs' | 'sigma';

/** The stop's distance from the entry, a buy's below and a sell's above; null when it is on the wrong side. */
export function stopDistance(side: Side, entry: number | null, stop: number | null): number | null {
  if (entry === null || stop === null || !(entry > 0)) return null;
  const d = side === 'buy' ? entry - stop : stop - entry;
  return d > 0 ? d : null;
}

/** A distance in rupees said in the unit: percent of the entry, rupees, or normal days' moves (σ in percent). */
export function toUnit(dist: number, unit: StopUnit, entry: number, sigmaPct: number | null): number | null {
  if (!(entry > 0) || !(dist >= 0)) return null;
  if (unit === 'rs') return dist;
  if (unit === 'pct') return (dist / entry) * 100;
  return sigmaPct && sigmaPct > 0 ? dist / ((entry * sigmaPct) / 100) : null;
}

/** A value in the unit back to rupees. */
export function fromUnit(v: number, unit: StopUnit, entry: number, sigmaPct: number | null): number | null {
  if (!(entry > 0) || !(v >= 0)) return null;
  if (unit === 'rs') return v;
  if (unit === 'pct') return (entry * v) / 100;
  return sigmaPct && sigmaPct > 0 ? (v * entry * sigmaPct) / 100 : null;
}

/** The stop for a distance, on the tick and outward (a buy's down, a sell's up): never tighter than asked. */
export function stopAt(side: Side, entry: number, dist: number, tick = 0.05): number {
  return side === 'buy' ? onTick(entry - dist, tick, 'down') : onTick(entry + dist, tick, 'up');
}

/**
 * The stop slider's range in its unit: from close in to well out (5 % of the entry, or four normal moves, the
 * wider), stretched to take a stop already farther out. ₹ steps on the tick.
 */
export function stopRange(unit: StopUnit, entry: number, sigmaPct: number | null, tick = 0.05, current: number | null = null): Range {
  const farPct = Math.max(5, sigmaPct && sigmaPct > 0 ? 4 * sigmaPct : 0);
  let r: Range;
  if (unit === 'pct') r = { min: 0.1, max: farPct, step: 0.05 };
  else if (unit === 'sigma') r = { min: 0.25, max: Math.max(4, sigmaPct && sigmaPct > 0 ? 5 / sigmaPct : 4), step: 0.05 };
  else {
    const step = tick > 0 ? tick : 0.05;
    r = { min: step, max: Math.max(step * 10, Math.ceil((entry * farPct) / 100 / step) * step), step };
  }
  if (current !== null && current > r.max) r = { ...r, max: Math.ceil((current * 1.2) / r.step) * r.step };
  return { min: round6(r.min), max: round6(r.max), step: r.step };
}

/** The ticks a stop slider shows in its unit: whole percents, round rupees, or 1×, 1.5×, 2× (and 3×) a normal move. */
export function stopTicks(unit: StopUnit, r: Range): { at: number; label: string }[] {
  if (unit === 'sigma') return [1, 1.5, 2, 3].filter((x) => x <= r.max).map((x) => ({ at: x, label: `${x}×` }));
  if (unit === 'pct') {
    const each = r.max > 12 ? 5 : r.max > 6 ? 2 : 1;
    const out: { at: number; label: string }[] = [];
    for (let x = each; x <= r.max + 1e-9; x += each) out.push({ at: x, label: `${x}%` });
    return out;
  }
  const span = r.max - r.min;
  const nice = [0.5, 1, 2, 5, 10, 20, 25, 50, 100, 200, 250, 500, 1000];
  const each = nice.find((n) => span / n <= 5) ?? 1000;
  const out: { at: number; label: string }[] = [];
  for (let x = each; x <= r.max + 1e-9; x += each) out.push({ at: x, label: `₹${x.toLocaleString('en-IN')}` });
  return out;
}

/** The farthest a typed stop may be from the entry, as a share of it: wider is refused, never read as a price. */
export const STOP_FARTHEST = 0.3;

/**
 * A stop's box read; the answer is the stop's price. Marked figures mean what they say: `1.5%` a percent, `1.5×` normal
 * moves, `₹1462` a price (in the ₹ box a ₹ is its unit: a distance, or a price when no distance could be). A plain
 * figure is read both ways, in the box's unit and as a price on the stop's side, each only as a stop within 30% of
 * the entry: the one that can be is taken, and when both can be (an ₹18 stop on a ₹20 entry typed `18` in the % box)
 * the box asks which. A stop is never put far away (₹6 under ₹1,500) because a figure was over the slider's end.
 */
export function parseStop(text: string, o: { side: Side; entry: number | null; unit: StopUnit; sigmaPct: number | null; tick: number; max?: number }): Typed {
  const f = figure(text);
  if (!f) return null;
  if (o.entry === null || !(o.entry > 0)) return 'Set the entry first';
  if (!Number.isFinite(f.n) || !(f.n > 0) || f.r) return 'Type the stop’s distance or its price';
  const entry = o.entry;
  const far = entry * STOP_FARTHEST;
  const where = o.side === 'buy' ? 'under' : 'over';
  const asPrice = (): number | null => {
    const d = o.side === 'buy' ? entry - f.n : f.n - entry;
    return d > 0 && d <= far + 1e-9 ? onTick(f.n, o.tick, o.side === 'buy' ? 'down' : 'up') : null;
  };
  const asUnit = (u: StopUnit): number | null => {
    const d = fromUnit(f.n, u, entry, o.sigmaPct);
    return d !== null && d > 0 && d <= far + 1e-9 ? stopAt(o.side, entry, d, o.tick) : null;
  };
  const tooFar = `A stop goes ${where} the entry, at most 30% away: type its distance or its price`;
  if (f.pct) return asUnit('pct') ?? tooFar;
  if (f.x) return o.sigmaPct && o.sigmaPct > 0 ? (asUnit('sigma') ?? tooFar) : 'No normal-move figure for this stock: type a percent or a price';
  if (f.rs && o.unit !== 'rs') return asPrice() ?? tooFar;
  const p = asPrice();
  const u = asUnit(o.unit);
  if (p !== null && u !== null && Math.abs(p - u) > 1e-9) {
    const as = o.unit === 'pct' ? `${inrPlain(f.n)}%` : o.unit === 'sigma' ? `${inrPlain(f.n)}×` : `${inrPlain(f.n)} with the unit on %`;
    return `${inrPlain(f.n)} could be the price or the distance: type ₹${inrPlain(f.n)} for the price, or ${as}`;
  }
  return u ?? p ?? tooFar;
}

// ---------------------------------------------------------------- the target

export const R_RANGE: Range = { min: 0.5, max: 5, step: 0.1 };
export const R_TICKS = [1, 2, 3] as const;

/** The R a target is at (its distance over the stop's), or null. */
export function rOf(side: Side, entry: number | null, stop: number | null, target: number | null): number | null {
  const risk = stopDistance(side, entry, stop);
  if (risk === null || target === null || entry === null) return null;
  const gain = side === 'buy' ? target - entry : entry - target;
  return gain > 0 ? gain / risk : null;
}

/** The farthest R a plain figure in the target box is read as; above it a figure is a price, or refused. */
export const R_FARTHEST = 20;

/**
 * The target box: R (`2`, `2r`), or a price (`₹1650`, or a plain figure that cannot be an R but is a price on the
 * target's side). A plain figure that could be either (`15` on a ₹10 buy) is asked about, not guessed. Answers R.
 */
export function parseTargetR(text: string, o: { side: Side; entry: number | null; stop: number | null }): Typed {
  const f = figure(text);
  if (!f) return null;
  if (!Number.isFinite(f.n) || !(f.n > 0) || f.pct || f.x) return 'Type the target in R (2) or its price (₹1650)';
  const asPrice = (): number | null => {
    if (o.entry === null) return null;
    const gain = o.side === 'buy' ? f.n - o.entry : o.entry - f.n;
    return gain > 0 ? rOf(o.side, o.entry, o.stop, f.n) : null;
  };
  const onSide = o.entry !== null && (o.side === 'buy' ? f.n > o.entry : f.n < o.entry);
  if (f.r) return f.n <= R_FARTHEST ? f.n : `At most ${R_FARTHEST}R`;
  if (f.rs) return onSide ? (asPrice() ?? 'Set the stop first: a target’s R is over the stop’s distance') : `A target goes ${o.side === 'buy' ? 'over' : 'under'} the entry`;
  const rOk = f.n <= R_FARTHEST;
  if (rOk && onSide) return `${inrPlain(f.n)} could be R or a price: type ${inrPlain(f.n)}R, or ₹${inrPlain(f.n)} for the price`;
  if (rOk) return f.n;
  if (onSide) return asPrice() ?? 'Set the stop first: a target’s R is over the stop’s distance';
  return `Type the target in R (2) or its price, ${o.side === 'buy' ? 'over' : 'under'} the entry`;
}

// ---------------------------------------------------------------- a price around the last

/**
 * A price slider: the last price ± `pct` %, on the tick (a breakout's level from the last price up), stretched to take
 * a price already set outside it, so a key on the slider steps from that price and never jumps it to the slider's end.
 */
export function priceRange(last: number, tick = 0.05, pct = 5, upOnly = false, current: number | null = null): Range {
  const t = tick > 0 ? tick : 0.05;
  let min = upOnly ? onTick(last, t, 'down') : onTick(last * (1 - pct / 100), t, 'down');
  let max = onTick(last * (1 + pct / 100), t, 'up');
  if (current !== null && Number.isFinite(current) && current > 0) {
    if (current < min) min = onTick(current, t, 'down');
    if (current > max) max = onTick(current, t, 'up');
  }
  return { min, max, step: t };
}

/** The price slider's ticks: −2 %, −1 %, the last price, +1 %, +2 % (a breakout's from the last price up). */
export function priceTicks(last: number, r: Pick<Range, 'min' | 'max'>): { at: number; label: string }[] {
  return [-2, -1, 0, 1, 2]
    .map((p) => ({ at: last * (1 + p / 100), label: p === 0 ? 'LTP' : `${p > 0 ? '+' : '−'}${Math.abs(p)}%` }))
    .filter((x) => x.at >= r.min - 1e-9 && x.at <= r.max + 1e-9);
}

/** The price against the last in words: "at the last price", "0.33% under the last price". */
export function vsLastWords(price: number | null, last: number | null): string {
  if (price === null || last === null || !(last > 0)) return '';
  const p = ((price - last) / last) * 100;
  if (Math.abs(p) < 0.005) return 'at the last price';
  return `${Math.abs(p).toFixed(2)}% ${p > 0 ? 'over' : 'under'} the last price`;
}

// ---------------------------------------------------------------- a ladder's split

/** The split slider: −1 (more at the top) to 1 (more at the bottom), 0 even. */
export const TILT_RANGE: Range = { min: -1, max: 1, step: 0.1 };

/** Each leg's weight, the top leg first: even at 0, a straight ramp leaning to the bottom (tilt > 0) or top (< 0). */
export function tiltWeights(n: number, tilt: number): number[] {
  const t = Math.min(1, Math.max(-1, tilt));
  return Array.from({ length: n }, (_, i) => 1 + t * (n > 1 ? (2 * i) / (n - 1) - 1 : 0) * 0.8);
}

/**
 * `lots` lots over the weights: one each, the rest by weight, the largest remainders first (the lower leg on a
 * tie), as lib/ladder's `ladderOf` splits. The counts sum to `lots` (or are all zero when there are fewer lots than legs).
 */
export function splitLots(lots: number, weights: readonly number[]): number[] {
  const k = weights.length;
  if (k === 0 || lots < k) return weights.map(() => 0);
  const total = weights.reduce((s, w) => s + w, 0);
  const extra = lots - k;
  const exact = weights.map((w) => (extra * w) / total);
  const got = exact.map((x) => Math.floor(x + 1e-9));
  let left = extra - got.reduce((s, g) => s + g, 0);
  const order = [...weights.keys()].sort((i, j) => exact[j]! - got[j]! - (exact[i]! - got[i]!) || j - i);
  for (const i of order) {
    if (left === 0) break;
    got[i]!++;
    left--;
  }
  return got.map((g) => g + 1);
}

/** Whole percents of the total for each leg, summing to exactly 100 (largest remainders). */
export function sharePcts(qtys: readonly number[]): number[] {
  const total = qtys.reduce((s, q) => s + q, 0);
  if (!(total > 0)) return qtys.map(() => 0);
  const exact = qtys.map((q) => (q / total) * 100);
  const got = exact.map((x) => Math.floor(x));
  let left = 100 - got.reduce((s, g) => s + g, 0);
  const order = [...qtys.keys()].sort((i, j) => exact[j]! - got[j]! - (exact[i]! - got[i]!) || i - j);
  for (const i of order) {
    if (left <= 0) break;
    got[i]!++;
    left--;
  }
  return got;
}

/** The split in words: "even", "more at the bottom", "a little more at the top". */
export function tiltWords(tilt: number): string {
  if (Math.abs(tilt) < 0.05) return 'even';
  const where = tilt > 0 ? 'the bottom (lower prices)' : 'the top';
  return `${Math.abs(tilt) < 0.45 ? 'a little more' : Math.abs(tilt) < 0.85 ? 'more' : 'much more'} at ${where}`;
}

// ---------------------------------------------------------------- words for a screen reader

const money = (v: number, digits = 2) => `₹${v.toLocaleString('en-IN', { minimumFractionDigits: digits, maximumFractionDigits: digits })}`;
const plain = (v: number) => String(Number(v.toFixed(2)));

export const riskText = (pct: number, rs: number): string => `Risk ${plain(pct)} percent, ${money(rs, 0)}`;
export function stopText(value: number, unit: StopUnit, stop: number | null): string {
  const what = unit === 'pct' ? `${plain(value)} percent from the entry` : unit === 'rs' ? `${money(value)} a share from the entry` : `${plain(value)} times a normal day’s move`;
  return `Stop ${what}${stop !== null ? `, at ${money(stop)}` : ''}`;
}
export const targetText = (r: number, price: number | null): string => `Target ${plain(r)} R${price !== null ? `, at ${money(price)}` : ''}`;
export const priceText = (label: string, price: number, last: number | null): string => `${label} ${money(price)}${last ? `, ${vsLastWords(price, last).replace('%', ' percent')}` : ''}`;
