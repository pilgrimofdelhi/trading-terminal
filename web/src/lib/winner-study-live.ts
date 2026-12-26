/**
 * The Winner Study's answers from the server (bins/server winner_study.rs), each
 * asked once for all that show it: the chart's layer, the cards and the table.
 * The first answer of a day's prices can take half a minute: asked again until
 * it is in. A chart in disguise (Train my eye) has its own put here.
 */
import { createSignal } from 'solid-js';
import { errorText } from './api';
import { authHeaders } from './owner';
import { type CaseList, type History, marketRows, parseCases, parseHistory, type MarketDay } from './winner-study';
import type { CaseRow } from './winners';

export class Refused extends Error {
  constructor(readonly status: number, message: string) {
    super(message);
  }
}
/** The server is working out the market's figures for the first time: how long it has been waited for. */
export const [waiting, setWaiting] = createSignal(false);
const AGAIN_MS = 2_500;
const PATIENCE_MS = 5 * 60_000;

export async function ask<T>(path: string, parse: (r: unknown) => T | null, init: { method?: string; body?: unknown } = {}): Promise<T> {
  const until = Date.now() + PATIENCE_MS;
  for (;;) {
    const res = await fetch(`/api/winner-study${path}`, { method: init.method ?? 'GET', headers: { ...authHeaders(), ...(init.body === undefined ? {} : { 'content-type': 'application/json' }) }, body: init.body === undefined ? undefined : JSON.stringify(init.body) });
    if (res.status === 202 && Date.now() < until) {
      setWaiting(true);
      await new Promise((ok) => setTimeout(ok, AGAIN_MS));
      continue;
    }
    setWaiting(false);
    const raw = await res.json().catch(() => null);
    if (!res.ok || res.status === 202) throw new Refused(res.status, res.status === 401 ? 'Sign in as this server’s owner to use the Winner Study.' : ((raw as { error?: string } | null)?.error ?? `The server answered ${res.status}.`));
    const got = parse(raw);
    if (got === null) throw new Error('The server’s answer could not be read.');
    return got;
  }
}

const FRESH_MS = 10 * 60_000;
const held = new Map<string, { at: number; got: Promise<unknown> }>();
function once<T>(key: string, get: () => Promise<T>): Promise<T> {
  const h = held.get(key);
  if (h && Date.now() - h.at < FRESH_MS) return h.got as Promise<T>;
  const got = get();
  held.set(key, { at: Date.now(), got });
  // A failure is not kept; nor many stocks for ever.
  got.catch(() => held.get(key)?.got === got && held.delete(key));
  if (held.size > 60) held.delete(held.keys().next().value!);
  return got;
}
const DISGUISED = /^index:EYE_/;
const given = new Map<string, { history: History; days: MarketDay[] }>();
/** A disguised chart's own, in place of the last one's. */
export function give(market: string, history: History, days: MarketDay[]): void {
  given.clear();
  given.set(market, { history, days });
}
const enc = encodeURIComponent;
/** A stock's trends, as they stood on `until` where one is given: a replay is told nothing after its bar. */
export const stockHistory = (market: string, until?: string): Promise<History> =>
  DISGUISED.test(market) ? (given.has(market) ? Promise.resolve(given.get(market)!.history) : Promise.reject(new Error('This chart is over.'))) : once(`${market}|${until ?? ''}`, () => ask(`/stock?market=${enc(market)}${until ? `&until=${until}` : ''}`, parseHistory));
export const marketDays = (market = ''): Promise<MarketDay[]> => (DISGUISED.test(market) ? Promise.resolve(given.get(market)?.days ?? []) : once('market', () => ask('/market', (r) => marketRows((r as { days?: unknown } | null)?.days))));
/** The chart the trends were last drawn on, and the bars it has: what the Winner Study waits for to zoom. */
export const [drawnOn, setDrawnOn] = createSignal<{ sid: string; market: string; timeframe: string; from: number; to: number; bars: number } | null>(null);

export interface Note {
  tags: string[];
  note: string;
  /** By the day a trend began. */
  trends?: Record<string, { tags: string[]; note: string }>;
}
export interface Notes {
  note: Note;
  /** Every tag he has used, the most used first. */
  tags: string[];
}
const parseNotes = (r: unknown): Notes | null => {
  const n = r as Notes | null;
  return n && Array.isArray(n.tags) && Array.isArray(n.note?.tags) && typeof n.note.note === 'string' ? n : null;
};
export const notesOf = (market: string): Promise<Notes> => ask(`/notes?market=${enc(market)}`, parseNotes);
export const saveNote = (market: string, trend: string | null, tags: string[], note: string): Promise<Notes> => ask('/notes', parseNotes, { method: 'PUT', body: { market, trend, tags, note } });
export const caseList = (): Promise<CaseList> => ask('/cases', parseCases);

// ---------------------------------------------------------------- Train my eye

export interface Score {
  done: number;
  buys: number;
  buysWon: number;
  skips: number;
  skipsWon: number;
  /** Shown without choosing. */
  shown: number;
  of: number;
  /** Winners of 100 cases of the study the set is from. */
  mix: number;
}
export interface EyeCard {
  over: false;
  symbol: string;
  n: number;
  weeks: number;
  /** Whether it can go on a week more. */
  more: boolean;
  setup: string;
  history: History;
  market: MarketDay[];
  score: Score;
}
export type Eye = EyeCard | { over: true; score: Score } | { none: true };
export interface EyeAnswer {
  market: string;
  case: CaseRow;
  answer: { said: 'buy' | 'skip' | null; weeks: number; won: boolean };
  score: Score;
  over: boolean;
}
const parseEye = (r: unknown): Eye | null => {
  const e = r as Record<string, unknown> | null;
  if (!e) return null;
  if (e.none === true || e.over === true) return e as unknown as Eye;
  const market = marketRows(e.market);
  return typeof e.symbol === 'string' && parseHistory(e.history) && market ? ({ ...e, market } as unknown as Eye) : null;
};
export const eyeCard = (): Promise<Eye> => ask('/train', parseEye);
export const eyeMore = (): Promise<Eye> => ask('/train/more', parseEye, { method: 'POST' });
export const eyeNew = (): Promise<Eye> => ask('/train/new', parseEye, { method: 'POST' });
export const eyeAnswer = (symbol: string, said: 'buy' | 'skip' | null, reasons: string[]): Promise<EyeAnswer> => ask('/train/answer', (r) => ((r as EyeAnswer | null)?.case ? (r as EyeAnswer) : null), { method: 'POST', body: { symbol, said, reasons } });
export { errorText };
