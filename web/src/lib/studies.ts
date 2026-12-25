/**
 * What Edge Lab's studies share: a difference and how sure it is, an account's
 * and an index's figures, the days a price tore apart, and their words
 * (crates/edgelab plans/). Pure.
 */
import { signedPct } from './trade-analytics';

export type Word = 'up' | 'down' | 'luck' | 'few';

export interface Gap {
  gap: number;
  ci90: [number, number] | null;
  halves: [number | null, number | null];
  verdict: Word;
}
export interface Figures {
  from: string;
  to: string;
  end: number;
  total: number;
  aYear: number;
  fall: number;
  underDays: number;
  years: [number, number][];
}
export interface IndexRow {
  id: 'nifty50' | 'nifty200' | 'nifty500';
  whole: Figures | null;
  later: Figures | null;
}
/** The same trades over a part of the time: how many a list, and their averages. */
export interface Side {
  n: number;
  won: number;
  ret: number;
  over: number;
  aYear: number;
}
/** A day a stock's price tore apart overnight, and the trades left out for it. */
export interface Torn {
  symbol: string;
  day: string;
  change: number;
  trades: number;
}
export interface Lists {
  /** The 5th, 50th and 95th of 100 lists. */
  aYear: [number, number, number];
  fall: [number, number, number];
  worstFall: number;
  tradesAYear: number;
  invested: number;
  ahead: number | null;
}

export const INDICES: Record<IndexRow['id'], string> = { nifty50: 'NIFTY 50', nifty200: 'NIFTY 200', nifty500: 'NIFTY 500' };
export const WORDS: Record<Word, string> = { up: 'Clearly better', down: 'Clearly worse', luck: 'Could be luck', few: 'Too few to judge' };
export const points = (v: number | null | undefined) => (v === null || v === undefined ? '–' : signedPct(v).replace('%', ''));
const MONTH = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'June', 'July', 'Aug', 'Sept', 'Oct', 'Nov', 'Dec'];
export const dayWords = (d: string) => `${Number(d.slice(8))} ${MONTH[Number(d.slice(5, 7)) - 1]} ${d.slice(0, 4)}`;
/** Which stocks are bought. */
export const ENTRY = 'A strong stock in an uptrend: over its 50-day average, that over the 150-day and over a rising 200-day, at least 30% over its 52-week low and within 25% of its high, and stronger over the past year than about 80 of every 100 liquid stocks. It is the Screener’s Trend template with an RS rating of 80 or more.';
