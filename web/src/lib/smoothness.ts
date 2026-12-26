/**
 * Smoothness as the page words it: how steadily a stock moved over the last
 * year, 0 to 100, worked out by the server (crates/screens smooth.rs) and sent
 * with every stock's health and every screen's hit. Here only its words, its
 * tooltip and the lists' one filter ("Hide choppy stocks"), kept in this
 * browser and off until asked for.
 */
import { createSignal } from 'solid-js';
import { readJson, writePref } from './prefs';

export interface Smoothness {
  /** 0 to 100, higher smoother; null for a stock too new or rarely traded (`word` says which). */
  score: number | null;
  word: string;
  way: 'rising' | 'falling' | 'sideways';
  /** The three parts, 0 to 100 each. */
  straight: number;
  pullback: number;
  progress: number;
  /** How far under its last high it typically stood, in percent. */
  dip: number;
  /** Percent of the days it could not be traded. */
  stuck: number;
  /** The last six months alone. */
  six: number | null;
  six_word: string | null;
}

const RAISED = ['Very smooth', 'Smooth'];
const CHOPPY = ['Choppy', 'Very choppy', 'Hard to trade'];

/** Green for a smooth riser, red for a choppy stock, plain for the rest: a smooth fall is no good thing. */
export const smoothTone = (s: Smoothness | null | undefined): 'up' | 'down' | undefined => (!s || s.score === null ? undefined : CHOPPY.includes(s.word) ? 'down' : RAISED.includes(s.word) && s.way === 'rising' ? 'up' : undefined);

/** `Smooth · 78`, `Smooth, falling · 78`, `— · too new`. */
export const smoothText = (s: Smoothness): string => (s.score === null ? `— · ${s.word.toLowerCase()}` : `${s.word}${s.way === 'rising' ? '' : `, ${s.way}`} · ${s.score}`);

/** What it means and what it is made of, in a few sentences. */
export function smoothTip(s: Smoothness | null | undefined): string {
  const what = 'Smoothness: how steadily it moved over the last year. 100 is a clean grind, 0 whips up and down';
  if (!s) return `${what}. Not worked out for this stock yet`;
  if (s.score === null) return `${what}. ${s.word === 'Too new' ? 'No figure yet: it needs about six months of trading days' : 'No figure: it trades on too few days'}`;
  const falling = s.way === 'falling';
  const parts = [
    `straightness ${s.straight} (how close it kept to one steady line)`,
    `${falling ? 'bounces' : 'pullbacks'} ${s.pullback} (typically ${s.dip.toFixed(0)}% ${falling ? 'over its last low' : 'under its last high'})`,
    `progress ${s.progress} (how much of the ground it covered it kept)`,
  ];
  const stuck = s.stuck > 2 ? ` It could not be traded on ${s.stuck.toFixed(0)}% of the days (one price all day, as when locked at its circuit, or no trade), which counts against it.` : '';
  const six = s.six === null ? '' : ` Last 6 months: ${s.six_word} · ${s.six}.`;
  return `${what}. This one: ${smoothText(s)}. Each of 100: ${parts.join(', ')}.${stuck}${six} It does not say how far a stock goes, nor how wide its days are (ADR)`;
}

// ---------------------------------------------------------------- the lists' filter
export interface SmoothFilter {
  /** Hide choppy stocks. */
  hide: boolean;
  /** At least this over the year, and over six months. */
  min: number | null;
  min6: number | null;
  /** The six months as a column of their own. */
  six: boolean;
}
const KEY = 'smooth-filter';
export const OFF: SmoothFilter = { hide: false, min: null, min6: null, six: false };

const least = (v: unknown): number | null => (typeof v === 'number' && v > 0 && v <= 100 ? Math.round(v) : null);
/** A kept filter read back; anything else is off. */
export function readFilter(raw: unknown): SmoothFilter {
  const r = (raw && typeof raw === 'object' ? raw : {}) as Record<string, unknown>;
  return { hide: r.hide === true, min: least(r.min), min6: least(r.min6), six: r.six === true };
}

const [filter, setSignal] = createSignal(readFilter(readJson(KEY)));
export { filter as smoothFilter };
export function setSmoothFilter(change: Partial<SmoothFilter>): void {
  const next = readFilter({ ...filter(), ...change });
  setSignal(next);
  writePref(KEY, JSON.stringify(next));
}

export const filterOn = (f: SmoothFilter): boolean => f.hide || f.min !== null || f.min6 !== null;

/**
 * Whether a list keeps a stock. Smooth means smooth and rising: a smooth fall
 * goes with the choppy ones. "Hide choppy" keeps a stock too new to judge; a
 * least number cannot.
 */
export function keeps(f: SmoothFilter, s: Smoothness | null | undefined): boolean {
  if (!filterOn(f)) return true;
  if (!s || s.score === null) return f.min === null && f.min6 === null && (!s || s.word === 'Too new');
  return s.way === 'rising' && !(f.hide && CHOPPY.includes(s.word)) && s.score >= (f.min ?? 0) && (s.six ?? -1) >= (f.min6 ?? -1);
}
