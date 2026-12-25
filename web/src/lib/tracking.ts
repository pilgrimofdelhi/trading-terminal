/**
 * Edge Lab → Tracking: the shapes of a paper track (crates/edgelab
 * plans/track.rs works it out, the server writes a day of it each evening) and
 * what it says in plain words, shared by the page and its file. No verdict
 * before the time named when it began. Pure, but for its requests.
 */
import { elcall } from './edgelab';
import { dayWords } from './my-exit';
import type { Gap } from './swing-plans';
import { type Finding, signedPct } from './trade-analytics';

// ---------------------------------------------------------------- shapes

export interface Need {
  months: number;
  trades: number;
  sees: number | null;
  spread: number | null;
  years: number | null;
  studied: number | null;
}
export interface OpenRow {
  symbol: string;
  seen: string;
  bought: string;
  paid: number;
  now: number;
  ret: number;
  worth: number;
  gain: number;
  level: number;
  due: boolean;
}
export interface NextRow {
  symbol: string;
  seen: string;
  place: 'buy' | 'full' | 'held';
}
export type Why = 'stop' | 'trail' | 'average' | 'target' | 'cap' | 'gone' | 'torn';
export interface DoneRow {
  symbol: string;
  bought: string;
  sold: string;
  paid: number;
  price: number;
  ret: number;
  over: number;
  days: number;
  gain: number;
  why: Why;
}
export interface Line {
  day: string;
  main: number;
  own: number;
  lists: [number, number, number];
  nifty50: number | null;
  nifty500: number | null;
  late: boolean;
}
export interface Note {
  kind: 'revised' | 'scaled' | 'renamed' | 'torn' | 'gone' | 'lapsed';
  stock: string;
  day: string;
  figure: number | null;
  to: string | null;
}
export interface Track {
  id: string;
  version: number;
  current: boolean;
  startedAt: number;
  endedAt: number | null;
  from: string;
  capital: number;
  need: Need;
  day: string | null;
  sessions: number;
  late: number;
  months: number;
  verdict: Gap | null;
  cash: number;
  open: OpenRow[];
  own: OpenRow[];
  tomorrow: NextRow[];
  sold: DoneRow[];
  ownSold: number;
  passed: [number, number];
  lines: Line[];
  every: { signals: number; bought: number; closed: number; ret: number | null; drawn: number; drawnRet: number | null };
  notes: Note[];
}
export interface TrackMeta {
  id: string;
  from: string | null;
  startedAt: number | null;
  endedAt: number | null;
  current: boolean;
}
export interface Tracks {
  tracks: TrackMeta[];
  need: Need;
  /** The day it is in India, by the server. */
  today: string;
  /** The newest day whose own files are in. */
  prices: string | null;
  working: boolean;
  trouble: string | null;
}

// ---------------------------------------------------------------- requests

const obj = (v: unknown): v is Record<string, unknown> => typeof v === 'object' && v !== null && !Array.isArray(v);
export const parseTracks = (r: unknown): Tracks | null => (obj(r) && Array.isArray(r.tracks) && obj(r.need) ? (r as unknown as Tracks) : null);
export const parseTrack = (r: unknown): Track | null => (obj(r) && typeof r.id === 'string' && ['open', 'own', 'tomorrow', 'sold', 'lines', 'notes'].every((k) => Array.isArray(r[k])) && obj(r.need) ? (r as unknown as Track) : null);

export const trackApi = {
  list: (f?: typeof fetch) => elcall('/tracks', {}, parseTracks, f),
  get: (id: string, f?: typeof fetch) => elcall(`/tracks/${encodeURIComponent(id)}`, {}, parseTrack, f),
  start: (replace: boolean, f?: typeof fetch) => elcall('/tracks', { method: 'POST', body: { replace } }, (r) => (obj(r) && typeof r.id === 'string' ? r.id : null), f),
  end: (id: string, f?: typeof fetch) => elcall(`/tracks/${encodeURIComponent(id)}/end`, { method: 'POST' }, () => true, f),
};

// ---------------------------------------------------------------- words

const num = (v: number) => Math.round(v).toLocaleString('en-IN');
export const rs = (v: number) => `${v < 0 ? '−' : ''}₹${num(Math.abs(v))}`;
/** `18 months`, `4½ years`. */
export function span(months: number): string {
  if (months < 24) return `${months} months`;
  const half = Math.round(months / 6) / 2;
  return `${Math.floor(half)}${half % 1 ? '½' : ''} years`;
}

export const WHY: Record<Why, string> = {
  stop: 'Closed 15% or more under the price paid',
  trail: 'Closed 20% or more under its highest close since the buy',
  average: 'Closed under the 50-day average',
  target: 'Target reached',
  cap: 'Held for two years, the longest there is',
  gone: 'Stopped trading: written out at its last close',
  torn: 'Its price tore apart overnight: set aside at the last close before, and not counted',
};
export const PLACES: Record<NextRow['place'], string> = { buy: 'Bought at the next open, on paper', full: 'No place unless one is freed', held: 'Held already' };

export const RULES: readonly string[] = [
  'What is bought: your main setup, a compression (a tight range, a flag or base, or a VCP) near the 20-day average, in a strong stock in an uptrend, on every liquid NSE stock. At the next open.',
  'What sells: a close 15% under the price paid, or later a close 20% under the highest close since the buy; at the next open. No targets. Nothing is held for more than 504 trading days, as in the study.',
  'How much: ₹10 lakh to begin with, 1% of the account at risk in each, so 6.67% of it in a position, ten positions at the most. With more signals than places, an order by chance decides, fixed by the stock’s name and the day. Parts of a share are allowed.',
  'Costs, slippage, days locked at a limit and days without trades: as in My entry and exit.',
  'Beside it, with the same money on the same days: your own plan with a 5% stop from the same signals; 50 lists of as many stocks drawn by chance from the same strong ones, sold the same way; NIFTY 50 and NIFTY 500.',
  'Nothing is changed on the way. Each evening’s decisions are written down once and never worked out again. Another rule means a new track; the old one stays to be read.',
];

export function needWords(n: Need): Finding {
  if (n.sees === null || n.spread === null || n.years === null) return { text: 'It will say nothing before {0} and {1} signals bought and sold again. Run “My entry and exit” on this computer first and the time is worked out from its figures.', values: [span(n.months), num(n.trades)] };
  return {
    text: 'It will say nothing before {0} and {1} signals bought and sold again. In the study, {2} trades over {3} years still left the difference between your setup and a random day uncertain by about {4} points a year either way, and a trade can last most of a year. After {0} a true difference of {5} points a year or more would show 8 times in 10; a smaller one may be missed.',
    values: [span(n.months), num(n.trades), num(n.studied ?? 0), n.years.toFixed(1), n.spread.toFixed(1), n.sees.toFixed(1)],
  };
}

/** The first line: no verdict before its time, whatever the figures are. */
export function headline(t: Track): Finding {
  const v = t.verdict;
  if (v) {
    const values = [Math.abs(v.gap).toFixed(1)];
    if (v.verdict === 'up') return { text: 'On days that had not come when this began, your setup clearly beat a random day of the same strong stocks, by {0} points for each year in the market.', values };
    if (v.verdict === 'down') return { text: 'On days that had not come when this began, your setup clearly did worse than a random day of the same strong stocks, by {0} points for each year in the market.', values };
    return { text: 'The time is over, and your setup is not shown to beat a random day of the same strong stocks: the difference could be luck.', values: [] };
  }
  if (!t.day) return { text: 'Begun. The first signals are read from the close of {0}, or of the next trading day after it, once NSE’s files are in that evening.', values: [dayWords(t.from)] };
  return { text: 'Too early to tell: {0} of {1} months, {2} of {3} signals bought and sold again.', values: [Math.floor(t.months), t.need.months, num(t.every.closed), num(t.need.trades)] };
}

/** What is known so far: counts and sums, no judgement. */
export function facts(t: Track): Finding[] {
  const l = t.lines.at(-1);
  if (!l) return [];
  const made = (v: number | null) => (v === null ? '–' : signedPct((v / t.capital - 1) * 100));
  const out: Finding[] = [
    { text: 'Since {0}: your setup {1}; your own plan, 5% stop, {2}; the lists drawn by chance {3} in the middle, {4} to {5} for nine in ten; NIFTY 50 {6}; NIFTY 500 {7}.', values: [dayWords(t.lines[0]!.day), made(l.main), made(l.own), made(l.lists[1]), made(l.lists[0]), made(l.lists[2]), made(l.nifty50), made(l.nifty500)] },
    { text: '{0} signals so far, {1} bought, {2} sold again. The account holds {3} of ten and passed over {4} for want of a place.', values: [num(t.every.signals), num(t.every.bought), num(t.every.closed), t.open.length, num(t.passed[0])] },
  ];
  if (t.late) out.push({ text: '{0} of {1} days were caught up later, as this computer was off: worked out in order, each from the prices up to that day alone.', values: [num(t.late), num(t.sessions)] });
  return out;
}

export function noteWords(n: Note): Finding {
  const day = dayWords(n.day);
  const f = n.figure ?? 0;
  if (n.kind === 'revised') return { text: '{0}: NSE changed the close of {1} by {2} afterwards. What was written stays.', values: [n.stock, day, signedPct(f)] };
  if (n.kind === 'scaled') return { text: '{0}: a split, bonus or the like on {1}; prices before it are multiplied by {2}, and the shares held divided by it.', values: [n.stock, day, Number(f.toPrecision(4))] };
  if (n.kind === 'renamed') return { text: '{0} is called {1} from {2} on.', values: [n.stock, n.to ?? '–', day] };
  if (n.kind === 'torn') return { text: '{0}: opened {1} against the close before ({2}), with no split known. Set aside, and not counted.', values: [n.stock, signedPct(f), day] };
  if (n.kind === 'gone') return { text: '{0}: no trades since {1}. Written out at that close.', values: [n.stock, day] };
  return { text: '{0}: seen on {1}, could not be bought in ten days.', values: [n.stock, day] };
}

/** The lines as paths over `w` by `h`: the lists' nine in ten as an area, the rest as lines. */
export function pathsOf(lines: readonly Line[], capital: number, w: number, h: number) {
  // Before the first close there was the money.
  const at = (f: (l: Line) => number | null) => [capital, ...lines.map((l) => f(l) ?? capital)];
  const all = { main: at((l) => l.main), own: at((l) => l.own), middle: at((l) => l.lists[1]), nifty50: at((l) => l.nifty50), nifty500: at((l) => l.nifty500) };
  const [low, high] = [at((l) => l.lists[0]), at((l) => l.lists[2])];
  const every = [...Object.values(all), low, high].flat();
  const [lo, hi] = [Math.min(...every), Math.max(...every)];
  const x = (i: number) => ((i / Math.max(1, lines.length)) * w).toFixed(1);
  const y = (v: number) => (h - ((v - lo) / (hi - lo || 1)) * h).toFixed(1);
  const path = (l: number[]) => l.map((v, i) => `${i ? 'L' : 'M'}${x(i)},${y(v)}`).join('');
  const band = `${path(high)}${low.map((v, i) => [v, i] as const).reverse().map(([v, i]) => `L${x(i)},${y(v)}`).join('')}Z`;
  return { lo, hi, band, main: path(all.main), own: path(all.own), middle: path(all.middle), nifty50: path(all.nifty50), nifty500: path(all.nifty500) };
}
