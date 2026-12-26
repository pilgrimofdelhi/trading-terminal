/**
 * The Trade Plan's "Keep strongest": the list ranked against itself by the
 * server (crates/engine strength.rs, the one definition), and which stocks go to the bench. Nothing here is applied by itself:
 * the panel saves what comes out only on the owner's click.
 */
import { call, type PlanEntry, type Result } from './trade.ts';

export interface StrengthRow {
  market: string;
  /** Its place in the list, 1 the strongest; those with no rank come after every ranked one. */
  order: number;
  /** 0 to 100, the average of `ranks`; null with no rank. */
  score: number | null;
  /** The share of the list it beats over a week, a month and three months, percent. */
  ranks: [number, number, number] | null;
  /** Its plain returns over the same, percent. */
  returns: [number, number, number] | null;
  /** Daily ATRs above its 50-day average, and whether that is stretched: a mark only. */
  atrs: number | null;
  stretched: boolean;
  /** Why it has no rank. */
  unranked: string | null;
}

export interface Strength {
  date: string;
  /** The close it is ranked at, and the one it should be at: later while that day's file is not in. */
  asOf: string | null;
  expected: string | null;
  ranked: number;
  rows: StrengthRow[];
}

const isObj = (v: unknown): v is Record<string, unknown> => typeof v === 'object' && v !== null && !Array.isArray(v);
const num = (v: unknown): number | null => (typeof v === 'number' && Number.isFinite(v) ? v : null);
const str = (v: unknown): string | null => (typeof v === 'string' && v ? v : null);
const three = (v: unknown): [number, number, number] | null => (Array.isArray(v) && v.length === 3 && v.every((x) => num(x) !== null) ? (v as [number, number, number]) : null);

export function parseStrength(raw: unknown): Strength | null {
  if (!isObj(raw) || !Array.isArray(raw.rows)) return null;
  const rows = raw.rows.filter(isObj).map((r): StrengthRow => {
    const ranks = three(r.ranks);
    const score = ranks && num(r.score);
    return {
      market: str(r.market) ?? '',
      order: num(r.order) ?? Infinity,
      score,
      ranks,
      returns: three(r.returns),
      atrs: num(r.atrs),
      stretched: r.stretched === true,
      unranked: score === null ? (str(r.unranked) ?? 'No rank') : null,
    };
  });
  return { date: str(raw.date) ?? '', asOf: str(raw.asOf), expected: str(raw.expected), ranked: num(raw.ranked) ?? rows.filter((r) => r.score !== null).length, rows: rows.filter((r) => r.market) };
}

/** The saved list of `date`, ranked: one request for the whole of it. */
export const loadStrength = (date: string, f?: typeof fetch): Promise<Result<Strength>> => call(`/strength?date=${encodeURIComponent(date)}`, { notFound: 'This server cannot rank a list by strength yet: update Stonky on the server.' }, parseStrength, f);

/**
 * The list with its `n` strongest off the bench and the rest on it, whoever
 * was there before; modes and products as they were. A stock the ranking has
 * not seen (added since) stays as it is.
 */
export function keepStrongest(items: readonly PlanEntry[], s: Strength, n: number): PlanEntry[] {
  const order = new Map(s.rows.map((r) => [r.market, r.order]));
  return items.map((i) => ({ ...i, benched: order.has(i.market) ? order.get(i.market)! > n : i.benched }));
}

/** Everyone off the bench. */
export const keepAll = (items: readonly PlanEntry[]): PlanEntry[] => items.map((i) => ({ ...i, benched: false }));

/** How the list is shown: as it was made, or by strength. */
export type StrengthSort = 'list' | 'strongest' | 'weakest';
export const nextSort = (s: StrengthSort): StrengthSort => (s === 'list' ? 'strongest' : s === 'strongest' ? 'weakest' : 'list');

/** `items` in the order asked; those with no rank last either way. */
export function sorted<T extends { market: string }>(items: readonly T[], s: Strength | null, by: StrengthSort): T[] {
  if (!s || by === 'list') return [...items];
  const at = new Map(s.rows.map((r) => [r.market, r]));
  const key = (i: T) => {
    const r = at.get(i.market);
    return !r || r.score === null ? Infinity : by === 'strongest' ? r.order : -r.order;
  };
  // `Infinity - Infinity` is no order: equal, so left as the list has them.
  return [...items].sort((a, b) => (key(a) === key(b) ? 0 : key(a) < key(b) ? -1 : 1));
}

/** The number typed: whole, 1 to 200 (the most a list holds); null for anything else. */
export function keepNumber(text: string): number | null {
  const n = Number(text.trim());
  return text.trim() !== '' && Number.isInteger(n) && n >= 1 && n <= 200 ? n : null;
}

/** `Tue 22 Dec`. */
export const closeDay = (date: string): string => new Date(`${date}T00:00:00Z`).toLocaleDateString('en-GB', { weekday: 'short', day: 'numeric', month: 'short', timeZone: 'UTC' }).replace(',', '');

const signed = (v: number): string => `${v > 0 ? '+' : v < 0 ? '−' : ''}${Math.abs(v).toFixed(1)}%`;

/** A row's strength in plain words. */
export function strengthTip(r: StrengthRow, s: Strength): string {
  if (r.score === null || !r.ranks) return `${r.unranked}. Stocks without a rank come last.`;
  const moved = r.returns ? ` Its price moved ${signed(r.returns[0])}, ${signed(r.returns[1])} and ${signed(r.returns[2])} over those periods.` : '';
  const far = r.stretched && r.atrs !== null ? ` It is stretched ${r.atrs.toFixed(1)} daily ATRs above its 50-day average. This is a warning only.` : '';
  return `Ranked ${r.order} of ${s.ranked}, with a score of ${r.score.toFixed(0)}. It beats ${Math.round(r.ranks[0])}% of the list over 1 week, ${Math.round(r.ranks[1])}% over 1 month and ${Math.round(r.ranks[2])}% over 3 months, after adjusting for volatility.${moved}${far} Based on the close of ${s.asOf ? closeDay(s.asOf) : '–'}.`;
}

/** What "Keep strongest" did, in a line. */
export function keptText(after: readonly PlanEntry[], s: Strength): string {
  const benched = after.filter((i) => i.benched).length;
  const on = after.length - benched;
  const lost = s.rows.length - s.ranked;
  const none = lost ? ` ${lost} ${lost === 1 ? 'has no rank and comes' : 'have no rank and come'} last: point at the – in Strength for why.` : '';
  return `${benched ? `Kept the strongest ${on} of ${after.length}; ${benched} on the bench.` : `The list has only ${after.length}: all kept.`}${none}`;
}
