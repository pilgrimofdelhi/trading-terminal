/**
 * Smoothness as the page words it: how cleanly a stock got here, bottom to
 * top, 0 to 100 (crates/screens smooth.rs). The server sends it, of daily bars,
 * with every stock's health and every screen's hit; a chart of another
 * timeframe measures its own bars (lib/smooth-bars). Here its words, its
 * tooltip and the lists' one filter ("Hide choppy stocks"), kept in this
 * browser and off until asked for.
 */
import { createSignal } from 'solid-js';
import { readJson, writePref } from './prefs';
import { tfLabel } from './timeframes';

export interface Smoothness {
  /** 0 to 100, higher smoother; null with too few bars (`word` says why). */
  score: number | null;
  word: string;
  way: 'rising' | 'falling' | 'sideways';
  /** The three parts, 0 to 100 each. */
  straight: number;
  swings: number;
  depth: number;
  /** The move it is told of: since when (epoch ms), how far in percent, */
  since: number;
  moved: number;
  /** how many swings against it, and how deep they typically were, in percent. */
  count: number;
  deep: number;
  /** Percent the rest of the bars weigh. */
  rest: number;
  /** The first bar read, and how many. */
  from: number;
  bars: number;
  /** Percent of the bars it could not be traded in. */
  stuck: number;
}

const RAISED = ['Very smooth', 'Smooth'];
const CHOPPY = ['Choppy', 'Very choppy', 'Hard to trade'];

/** Green for a smooth riser, red for a choppy stock, plain for the rest: a smooth fall is no good thing. */
export const smoothTone = (s: Smoothness | null | undefined): 'up' | 'down' | undefined => (!s || s.score === null ? undefined : CHOPPY.includes(s.word) ? 'down' : RAISED.includes(s.word) && s.way === 'rising' ? 'up' : undefined);

/** `Smooth · 72 · D`, `Smooth, falling · 72 · 5m`, `— · too new`: the timeframe it was measured on last. */
export const smoothText = (s: Smoothness, tf = '1d'): string => `${s.score === null ? `— · ${s.word.toLowerCase()}` : `${s.word}${s.way === 'rising' ? '' : `, ${s.way}`} · ${s.score}`} · ${tfLabel(tf)}`;

const NAMES: Record<string, string> = { '1d': 'daily', '1w': 'weekly', '1M': 'monthly' };
const dayOf = (ms: number) => new Date(ms).toLocaleDateString('en-IN', { day: 'numeric', month: 'short', year: 'numeric', timeZone: 'UTC' });

/** What it means and what it is made of, in a few sentences. `at` writes a bar's time, on a chart of minutes or hours; `nights`: its market closes between sessions. */
export function smoothTip(s: Smoothness | null | undefined, tf = '1d', at = dayOf, nights = false): string {
  const what = `Smoothness on the ${NAMES[tf] ?? tf} chart shows how cleanly the stock trends, from 0 to 100`;
  if (!s) return `${what}. It has not been calculated for this stock yet.`;
  if (s.score === null) return `${what}. ${s.word === 'Rarely traded' ? 'There is no score because the stock trades on too few days.' : `There is no score yet because only ${s.bars} bars are available.`}`;
  const falling = s.way === 'falling';
  const pct = (v: number) => `${Math.abs(v).toFixed(Math.abs(v) < 10 ? 1 : 0)}%`;
  const against = falling ? 'bounce' : 'swing';
  const told = `${s.moved < 0 ? 'Down' : 'Up'} ${pct(s.moved)} since ${s.rest > 50 ? '' : falling ? 'its high on ' : 'its low on '}${at(s.since)}, with ${s.count === 0 ? `no real ${against} against the move` : `${s.count} ${against}${s.count === 1 ? '' : 's'} against the move, ${s.count === 1 ? '' : 'typically '}${pct(s.deep)} ${falling ? 'high' : 'deep'}`}.`;
  const parts = `Straightness ${s.straight}: how close price stays to one steady line. Swings ${s.swings}: how few and shallow the moves against the trend are. Depth ${s.depth}: how close price stays to its ${falling ? 'low' : 'high'}.`;
  const read = `Based on ${s.bars} bars since ${at(s.from)}. ${s.rest > 50 ? `The current move is short or has not recovered its last fall, so all of these bars count` : `Bars before the current move carry ${s.rest}% weight`}.${nights ? ' An overnight gap counts as one bar’s move.' : ''}`;
  const stuck = s.stuck > 5 ? ` It could not be traded in ${s.stuck.toFixed(0)}% of these bars, because it was locked at its circuit or had no trades.` : '';
  return `${what}. ${told} ${parts} ${read}${stuck}`;
}

// ---------------------------------------------------------------- the lists' filter
export interface SmoothFilter {
  /** Hide choppy stocks. */
  hide: boolean;
  /** At least this. */
  min: number | null;
}
const KEY = 'smooth-filter';
export const OFF: SmoothFilter = { hide: false, min: null };

const least = (v: unknown): number | null => (typeof v === 'number' && v > 0 && v <= 100 ? Math.round(v) : null);
/** A kept filter read back; anything else is off. */
export function readFilter(raw: unknown): SmoothFilter {
  const r = (raw && typeof raw === 'object' ? raw : {}) as Record<string, unknown>;
  return { hide: r.hide === true, min: least(r.min) };
}

const [filter, setSignal] = createSignal(readFilter(readJson(KEY)));
export { filter as smoothFilter };
export function setSmoothFilter(change: Partial<SmoothFilter>): void {
  const next = readFilter({ ...filter(), ...change });
  setSignal(next);
  writePref(KEY, JSON.stringify(next));
}

export const filterOn = (f: SmoothFilter): boolean => f.hide || f.min !== null;

/**
 * Whether a list keeps a stock. Smooth means smooth and rising: a smooth fall
 * goes with the choppy ones. "Hide choppy" keeps a stock too new to judge; a
 * least number cannot.
 */
export function keeps(f: SmoothFilter, s: Smoothness | null | undefined): boolean {
  if (!filterOn(f)) return true;
  if (!s || s.score === null) return f.min === null && (!s || s.word === 'Too new');
  return s.way === 'rising' && !(f.hide && CHOPPY.includes(s.word)) && s.word !== 'Hard to trade' && s.score >= (f.min ?? 0);
}
