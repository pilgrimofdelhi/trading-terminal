/**
 * Edge Lab's Winners study: its shapes (crates/edgelab plans/winners) and its
 * words. What each figure means and when a word is used is fixed there and in
 * docs/edgelab/winners-study.md; nothing here chooses. Pure.
 */
import { dayWords, type Torn } from './studies';
import type { Finding } from './trade-analytics';

export type Verdict = 'strong' | 'some' | 'none' | 'few' | 'built';
export interface Apart {
  /** Of 100 pairs of a winner and a failure, those the winner has the larger value in. */
  pairs: number | null;
  ci90: [number, number] | null;
  sameWeek: number | null;
  halves: [number | null, number | null];
  verdict: Verdict;
}
export interface TraitRow {
  id: TraitId;
  group: GroupId;
  winners: number | null;
  failures: number | null;
  known: [number, number];
  from: number;
  to: number;
  apart: Apart;
}
export interface StageRow {
  id: string;
  at: (number | null)[];
  known: number[];
}
export interface SignRow {
  id: string;
  top: number | null;
  middle: number | null;
  known: number;
  apart: Apart;
}
export interface Rate {
  n: number;
  won: number;
}
export interface Check {
  id: TraitId;
  over: boolean;
  cut: number;
  /** Setups with it, and without. */
  before: [Rate, Rate];
  after: [Rate, Rate];
  verdict: 'held' | 'not' | 'few';
}
export interface Part {
  id: string;
  before: Rate;
  after: Rate;
  failed: number;
  going: number;
}
export type Outcome = 'winner' | 'failure' | 'between' | 'open';
export type SetupKind = 'trend-template' | 'flat-base' | 'vcp';
export interface CaseRow {
  symbol: string;
  market: string | null;
  sector: string | null;
  setups: SetupKind[];
  start: string;
  setup: string;
  buy: string;
  top: string;
  end: string | null;
  outcome: Outcome;
  ended: 'average' | 'gone' | 'open';
  rise: number;
  riseStart: number;
  back: number | null;
  /** Start to top, setup to top, top to end. */
  weeks: [number, number, number];
  pivots: [number, number, number];
  traits: (number | null)[];
}
export interface MarketWeek {
  day: string;
  above20: number | null;
  above50: number | null;
  above200: number | null;
  up4: number;
  down4: number;
}
export interface WinnersResult {
  from: string;
  to: string;
  sessions: number;
  stocks: number;
  gone: number;
  withResults: [number, number];
  left: { trends: number; noSetup: number; far: number; thin: number; unbuyable: number; torn: number };
  torn: Torn[];
  score: { stocks: number; winners: number; failures: number; between: number; open: number; openWinners: number; reached: [number, number, number]; weeks: number | null; rise: number | null; back: number | null };
  tests: number;
  block: number;
  markets: number;
  traits: TraitRow[];
  finished: number;
  long: number;
  stages: StageRow[];
  signs: SignRow[];
  split: string;
  /** Setups of the year before `split`, in neither part of the checklist; and of the last nine months, compared nowhere yet. */
  across: number;
  young?: number;
  checks: Check[];
  byChecks: Part[];
  allChecks: Part;
  byMarket: Part[];
  byYear: Part[];
  bySetup: Part[];
  cases: CaseRow[];
  market: MarketWeek[];
}
export interface Growth {
  day: string;
  end: string;
  sales: number | null;
  profit: number | null;
  source: 'real' | 'estimated' | 'lag';
}
/** One case, a week an entry (`/runs/{id}/stories/{n}`). */
export interface Story {
  symbol: string;
  days: string[];
  prices: [number, number, number, number][];
  volume: number[];
  average: (number | null)[];
  pivots: number[];
  marks: [number | null, number | null, number | null, number | null];
  quarters: Growth[];
  years: Growth[];
}
export const parseStory = (r: unknown): Story | null => (typeof r === 'object' && r !== null && Array.isArray((r as Story).days) && Array.isArray((r as Story).prices) ? (r as Story) : null);

// ---------------------------------------------------------------- figures

const MINUS = '−';
const dash = (v: number | null | undefined, f: (v: number) => string) => (v === null || v === undefined || !Number.isFinite(v) ? '–' : f(v));
const neg = (s: string) => s.replace('-', MINUS);
export const num = (v: number) => v.toLocaleString('en-IN');
export const pct0 = (v: number | null | undefined) => dash(v, (v) => neg(`${Math.abs(v) < 0.5 ? 0 : v.toFixed(0)}%`));
export const signed0 = (v: number | null | undefined) => dash(v, (v) => `${v >= 0.5 ? '+' : ''}${pct0(v)}`);
/** Growth on next to nothing runs to thousands: past +999% its size says no more. */
export const growthTxt = (v: number | null | undefined) => (v !== null && v !== undefined && v > 999.5 ? 'over +999%' : signed0(v));
const dec1 = (v: number) => neg(v.toFixed(1).replace(/^-0\.0$/, '0.0'));
export const weeksTxt = (v: number | null | undefined) => dash(v, (v) => { const n = Math.round(v); return `${n} week${n === 1 ? '' : 's'}`; });
export const part = (n: number, of: number): number | null => (of > 0 ? (n / of) * 100 : null);
export const rate = (r: Rate) => part(r.won, r.n);
export const both = (p: Part): Rate => ({ n: p.before.n + p.after.n, won: p.before.won + p.after.won });

type Kind = 'pct' | 'signed' | 'growth' | 'points' | 'times' | 'count' | 'plain' | 'weeks' | 'crore' | 'share' | 'days';
const SHOW: Record<Kind, (v: number) => string> = {
  pct: (v) => (Math.abs(v) < 10 ? `${dec1(v)}%` : pct0(v)),
  signed: signed0,
  growth: (v) => growthTxt(v),
  points: (v) => `${v > 0.05 ? '+' : ''}${dec1(v)} points`,
  times: (v) => `${v.toFixed(2)}×`,
  count: dec1,
  plain: (v) => v.toFixed(0),
  weeks: weeksTxt,
  crore: (v) => `₹${v < 100 ? v.toFixed(0) : num(Math.round(v))} crore`,
  share: (v) => `${pct0(v)} of setups`,
  days: (v) => `${pct0(v)} of days`,
};

/** The chart's indicator marks days under the average as well. */
export const PIVOT_RULE = 'An up day that closes above the 50-day average on more volume than any down day in the previous 10 days, as in the Screener. The chart’s own indicator does not require the 50-day average, so it can mark more.';

export type GroupId = 'growth' | 'years' | 'price' | 'volume' | 'market';
export const GROUPS: { id: GroupId; name: string; note?: string }[] = [
  { id: 'growth', name: 'Growth, by the quarter', note: 'Shown to look at only: no verdict is possible until more years of quarterly results are kept. There are about two years of it now. Companies that have left are missing, many of them failures, so growth compares survivors.' },
  { id: 'years', name: 'Growth, by the full year', note: 'For the years before that, and never mixed with the quarters above. Survivors only here too.' },
  { id: 'price', name: 'Price' },
  { id: 'volume', name: 'Volume' },
  { id: 'market', name: 'Market' },
];

/** In the server's order (its `TRAITS`): a case's `traits` are by it. */
export const TRAIT_IDS = ['profitTwo', 'salesTwo', 'profitNow', 'salesNow', 'profitFaster', 'margin', 'profitYear', 'salesYear', 'profitYearFaster', 'marginYear', 'rating', 'underHigh', 'baseWeeks', 'baseDepth', 'range', 'tight', 'overAverage', 'sinceStart', 'yearRise', 'sector', 'pivots', 'snorts', 'upDown', 'delivery', 'turnover', 'above20', 'above50', 'above200', 'upDays', 'newHighs', 'nifty200'] as const;
export type TraitId = (typeof TRAIT_IDS)[number];
export const TRAITS: Record<TraitId, { name: string; about: string; kind: Kind }> = {
  profitTwo: { name: 'Profit growth, 2 quarters before the start', about: 'Profit over the last 2 quarters known at the start, compared with the same 2 quarters a year earlier', kind: 'growth' },
  salesTwo: { name: 'Sales growth, 2 quarters before the start', about: 'Sales over the last 2 quarters known at the start, compared with the same 2 quarters a year earlier', kind: 'growth' },
  profitNow: { name: 'Profit growth, latest quarter', about: 'Profit in the last quarter known on the day of the setup, compared with the same quarter a year earlier', kind: 'growth' },
  salesNow: { name: 'Sales growth, latest quarter', about: 'Sales in the last quarter known on the day of the setup, compared with the same quarter a year earlier', kind: 'growth' },
  profitFaster: { name: 'Profit growth speeding up', about: 'Whether the latest quarter grew faster than the one before it', kind: 'share' },
  margin: { name: 'Profit margin, change on the year', about: 'Profit as a percent of sales, and how many points it changed from the same quarter a year earlier', kind: 'points' },
  profitYear: { name: 'Profit growth, last full year', about: 'Profit in the last full year known on the day of the setup, compared with the year before', kind: 'growth' },
  salesYear: { name: 'Sales growth, last full year', about: 'Sales in the last full year known on the day of the setup, compared with the year before', kind: 'growth' },
  profitYearFaster: { name: 'Yearly profit growth speeding up', about: 'Whether the last full year grew faster than the year before it', kind: 'share' },
  marginYear: { name: 'Profit margin, change in the last full year', about: 'Profit as a percent of sales, and how many points it changed from the year before', kind: 'points' },
  rating: { name: 'Strength against other stocks (RS)', about: 'The Screener’s RS rating, from 1 to 99', kind: 'plain' },
  underHigh: { name: 'Below the 52-week high', about: 'How far the close is below the 52-week high', kind: 'pct' },
  baseWeeks: { name: 'Base length', about: 'How long price had stayed within a 25% range from high to low', kind: 'weeks' },
  baseDepth: { name: 'Base depth, 10 weeks', about: 'The fall from the high to the low of the last 10 weeks', kind: 'pct' },
  range: { name: 'Average daily range (ADR)', about: 'The average high-to-low range over 20 days. Stocks that move more reach +50% more easily by luck too, so this is not counted as a finding.', kind: 'pct' },
  tight: { name: 'Tightness: last 10 days’ range', about: 'The daily range of the last 10 days as a percent of the 50 days before. Below 100% means it has tightened.', kind: 'pct' },
  overAverage: { name: 'Above the 30-week average', about: 'How far price is above the average that ends the trend when broken. More distance gives more room, which favours winners by luck too, so this is not counted as a finding.', kind: 'pct' },
  sinceStart: { name: 'Weeks since the start', about: 'Weeks from the first weekly close above the 30-week average to the setup', kind: 'weeks' },
  yearRise: { name: 'Rise in the 12 months before', about: 'How much the close has risen from a year earlier', kind: 'signed' },
  sector: { name: 'Its industry against NIFTY, 3 months', about: 'The average 3-month return of stocks in its industry (or sector, if there is no industry) minus NIFTY 50’s. It uses today’s industry lists.', kind: 'points' },
  pivots: { name: 'Pocket pivots in the 10 weeks before', about: PIVOT_RULE, kind: 'count' },
  snorts: { name: 'Bull Snorts in the 10 weeks before', about: 'Days with 3× the average volume that closed up and near the day’s high, as in the Screener', kind: 'count' },
  upDown: { name: 'Volume on up days against down days', about: 'Volume on up days compared with down days, over the 10 weeks before the setup', kind: 'times' },
  delivery: { name: 'Delivery', about: 'Share of traded volume taken as delivery, averaged over 4 weeks. Data covers only about the last year.', kind: 'pct' },
  turnover: { name: 'Traded a day', about: 'The average daily traded value (close × volume) over 20 days', kind: 'crore' },
  above20: { name: 'Stocks above their 20-day average', about: 'Share of all liquid stocks, counted as in Market Breadth', kind: 'pct' },
  above50: { name: 'Stocks above their 50-day average', about: 'Share of all liquid stocks, counted as in Market Breadth', kind: 'pct' },
  above200: { name: 'Stocks above their 200-day average', about: 'Share of all liquid stocks, counted as in Market Breadth', kind: 'pct' },
  upDays: { name: 'Days with more stocks up 4% than down 4%', about: 'Share of the last 20 days', kind: 'days' },
  newHighs: { name: 'New highs, of new highs and lows', about: 'New 52-week highs as a percent of new highs and lows combined, over the last 20 days', kind: 'pct' },
  nifty200: { name: 'NIFTY 50 over its 200-day average', about: 'Whether NIFTY 50 was above its 200-day average on the day of the setup', kind: 'share' },
};
export const showTrait = (id: TraitId, v: number | null | undefined) => dash(v, SHOW[TRAITS[id].kind]);
/** One stock's own: a yes or a no. */
export const showOwn = (id: TraitId, v: number | null | undefined) => (TRAITS[id].kind === 'share' ? dash(v, (v) => (v >= 50 ? 'Yes' : 'No')) : TRAITS[id].kind === 'count' ? dash(v, (v) => v.toFixed(0)) : showTrait(id, v));

/** What the checklist asks: `Strength against other stocks (RS): 90 or more`. */
export function askWords(c: Pick<Check, 'id' | 'over' | 'cut'>): string {
  const t = TRAITS[c.id];
  if (t.kind === 'share') return c.over ? t.name : `Not: ${t.name}`;
  const cut = t.kind === 'count' ? String(c.cut) : t.kind === 'pct' || t.kind === 'days' ? `${c.cut}%` : t.kind === 'signed' || t.kind === 'growth' ? `${neg(String(c.cut))}%` : t.kind === 'points' ? `${neg(String(c.cut))} points` : SHOW[t.kind](c.cut);
  return `${t.name}: ${c.over ? `${cut} or more` : `under ${cut}`}`;
}

export const STAGE_NAMES = ['Start: over 30-week average', 'Setup', 'Halfway', 'Top', 'End: under 30-week average'] as const;
/** The rows of the journey: a figure, or two side by side. */
export const STAGES: { ids: [string] | [string, string]; name: string; about: string; show: (v: number) => string }[] = [
  { ids: ['above20'], name: 'Stocks above 20-day', about: 'Share of all liquid stocks', show: pct0 },
  { ids: ['above50'], name: 'Stocks above 50-day', about: 'Share of all liquid stocks', show: pct0 },
  { ids: ['above200'], name: 'Stocks above 200-day', about: 'Share of all liquid stocks', show: pct0 },
  { ids: ['up4', 'down4'], name: 'Up 4% / down 4%, a day', about: 'The average number of stocks per day over the 5 days up to this point', show: (v) => v.toFixed(0) },
  { ids: ['newHighs'], name: 'New highs, of highs and lows', about: 'New highs as a percent of new highs and lows combined, over the 20 days up to this point', show: pct0 },
  { ids: ['profit'], name: 'Profit growth (YoY), by the quarter', about: 'Growth in the latest quarter known on that day', show: signed0 },
  { ids: ['sales'], name: 'Sales growth (YoY), by the quarter', about: 'Growth in the latest quarter known on that day', show: signed0 },
  { ids: ['profitYear'], name: 'Profit growth, by the full year', about: 'Growth in the latest full year known on that day, kept separate from the quarterly figures', show: signed0 },
  { ids: ['salesYear'], name: 'Sales growth, by the full year', about: 'Growth in the latest full year known on that day, kept separate from the quarterly figures', show: signed0 },
  { ids: ['pivotsMonth'], name: 'Pocket pivots a month', about: 'Counted over the 10 weeks up to this point', show: dec1 },
  { ids: ['upDown'], name: 'Volume, up days against down days', about: 'Measured over the 10 weeks up to this point', show: SHOW.times },
  { ids: ['overAverage'], name: 'Above the 30-week average', about: 'Based on the close', show: pct0 },
  { ids: ['rating'], name: 'RS rating', about: 'On a scale from 1 to 99', show: SHOW.plain },
  { ids: ['underHigh'], name: 'Below the 52-week high', about: 'Based on the close', show: pct0 },
  { ids: ['range'], name: 'Average daily range', about: 'The average over 20 days', show: SHOW.pct },
  { ids: ['sector'], name: 'Its industry against NIFTY, 3 months', about: 'The gap in percentage points', show: SHOW.points },
];
export const SIGNS: Record<string, { name: string; about: string; show: (v: number) => string }> = {
  pivots: { name: 'Pocket pivots', about: 'Counted over the 8 weeks', show: SHOW.plain },
  snorts: { name: 'Bull Snorts', about: 'Counted over the 8 weeks', show: SHOW.plain },
  upDown: { name: 'Volume, up days against down days', about: 'Measured over the 8 weeks', show: SHOW.times },
  eightWeeks: { name: 'Rise over the eight weeks', about: 'Measured from the first close to the last', show: signed0 },
  overAverage: { name: 'Above the 30-week average', about: 'Measured at the end of the 8 weeks', show: pct0 },
  rating: { name: 'RS rating', about: 'Measured at the end of the 8 weeks', show: SHOW.plain },
  range: { name: 'Average daily range', about: 'Measured over the 8 weeks', show: SHOW.pct },
  above20: { name: 'Stocks above their 20-day average', about: 'Measured at the end of the 8 weeks', show: pct0 },
  above50: { name: 'Stocks above their 50-day average', about: 'Measured at the end of the 8 weeks', show: pct0 },
  upDays: { name: 'Days with more stocks up 4% than down 4%', about: 'Share of days in the 8 weeks', show: pct0 },
  newHighs: { name: 'New highs, of highs and lows', about: 'Measured over the 8 weeks', show: pct0 },
};

// ---------------------------------------------------------------- words

export const VERDICTS: Record<Verdict, { name: string; dots: string; about: string }> = {
  strong: { name: 'Strong', dots: '●●●', about: 'A large gap that stays clear after allowing for every trait tested, holds in both halves of the period, and appears in setups from the same week too. Luck alone produced one about 1 time in 23. A real but moderate trait is missed about half the time.' },
  some: { name: 'Some', dots: '●●○', about: 'Clear only when this trait is tested alone. With random prices, 1 or 2 traits got this far each time, most often RS, stocks above the 200-day average, new highs, NIFTY above its 200-day average and base length.' },
  none: { name: 'No real gap', dots: '○○○', about: 'The gap is too small, differs between the two halves of the period, or could easily be luck. This does not prove that the trait has no effect.' },
  few: { name: 'Too few', dots: '', about: 'There are fewer than 30 winners or 30 failures with this figure, or fewer than 5 separate years. Only more time can settle this, not more stocks.' },
  built: { name: 'Built in', dots: '', about: 'This gap also appears with random prices because of how a rise is measured, so it is not a finding' },
};
export const HELD: Record<Check['verdict'], { mark: string; name: string; about: string }> = {
  held: { mark: '✓', name: 'Held up', about: 'Later setups that met this became winners at least a fifth more often than those that did not, and the figure separated winners from failures in the same way' },
  not: { mark: '×', name: 'Did not hold', about: 'The pattern did not repeat in later setups' },
  few: { mark: '–', name: 'Too few', about: 'There were fewer than 30 later setups on one side of this test' },
};
export const OUTCOMES: Record<Outcome, string> = { winner: 'Winner', failure: 'Failure', between: 'Between', open: 'Still going' };
export const KINDS: Record<SetupKind, string> = { 'trend-template': 'Trend template', 'flat-base': 'Flat base', vcp: 'VCP' };
export const MARKETS: Record<string, string> = { weak: 'Weak: under 30%', mixed: 'Mixed: 30 to 50%', good: 'Good: 50 to 70%', hot: 'Hot: over 70%' };

const lower = (s: string) => (/^[A-Z]{2}/.test(s) ? s : s.charAt(0).toLowerCase() + s.slice(1));
const list = (l: readonly string[]) => (l.length < 2 ? (l[0] ?? '') : `${l.slice(0, -1).join(', ')} and ${l.at(-1)}`);
/** Which way a trait leans: `more profit growth` is not said, the name and the side are. */
const sided = (t: TraitRow) => `${lower(TRAITS[t.id].name)} (winners ${(t.apart.pairs ?? 50) > 50 ? 'higher' : 'lower'})`;

export function headline(r: WinnersResult): Finding {
  const strong = r.traits.filter((t) => t.apart.verdict === 'strong');
  if (!r.score.winners) return { text: 'No setup rose 50% before its trend ended: there is nothing to compare.', values: [] };
  if (!strong.length) return { text: 'No trait was clear enough to rely on. {0} of {1} setups rose 50% or more. A real but moderate trait is missed about half the time, so this does not say that none matters.', values: [num(r.score.winners), num(r.cases.length)] };
  return { text: 'What clearly set winners apart at the setup, like for like: {0}.', values: [list(strong.map(sided))] };
}
/** Those of them that chance favours: how often each was found on 300 markets of chance is in docs/edgelab/winners-study.md. */
const LEAN: readonly TraitId[] = ['rating', 'above200', 'newHighs', 'nifty200', 'baseWeeks'];
const leaning = (l: TraitRow[]) => (l.some((t) => LEAN.includes(t.id)) ? list(l.filter((t) => LEAN.includes(t.id)).map((t) => lower(TRAITS[t.id].name))) : '');
export function lines(r: WinnersResult): Finding[] {
  const some = r.traits.filter((t) => t.apart.verdict === 'some');
  const held = r.checks.filter((c) => c.verdict === 'held').length;
  const out: Finding[] = [];
  out.push(some.length ? { text: 'Some sign, not proof, like for like: {0}. Of {1} traits judged, one or two get this far on prices of pure chance{2}.', values: [list(some.map(sided)), r.tests, leaning(some) ? `, most often ${leaning(some)}` : ''] } : { text: 'Of {0} traits judged, no other one stood out.', values: [r.tests] });
  out.push(
    r.checks.length
      ? { text: 'Checklist points found in the years before {0}: {1}. Held up after: {2}. On prices of pure chance about three in ten do.', values: [r.split.slice(0, 4), r.checks.length, held] }
      : { text: 'The years before {0} gave no trait clear enough for a checklist, or are too few to tell.', values: [r.split.slice(0, 4)] },
  );
  out.push({ text: 'This is the fifth study of the same years, and the later years were read by the ones before: take it as a clue, not proof. It is no trading result: no costs, no stop, and nobody sells at the top.', values: [] });
  return out;
}

/** What was left out and how it was done, in plain words. */
export function notes(r: WinnersResult): string[] {
  const l = r.left;
  return [
    `Every company on NSE and those that have left it since ${dayWords(r.from)}: ${num(r.stocks)} in all, ${num(r.gone)} of them gone. Weekly bars are made from the daily ones; a week counts once it is over.`,
    'Start: the first weekly close back over the average of 30 weeks, after one under it. Setup: the first day from then on that the Screener’s Trend template, Flat base or VCP lists the stock, at most 30% under its 52-week high, with ₹10 crore traded a day. End: the first weekly close under the average after that. Top: the highest close from the setup to the end. One setup a trend.',
    `Winner: 50% or more from the next open after the setup, at some close before the end. Failure: ended without reaching 15%. Those between are counted and not compared. A trend still going can be a winner and never a failure; ${num(r.score.open)} are still going without 50%, and count as setups that did not get there yet.`,
    `Failures end sooner than winners reach 50%, so the ${num(r.young ?? 0)} setups of the last nine months are left out wherever winners are held against failures, in the shares by market and by setup, and in the checklist. They are in the list of stories, the scoreboard and the years.`,
    `Left out of ${num(l.trends)} trends: ${num(l.noSetup)} with no setup, ${num(l.far)} with one only far under the high, ${num(l.thin)} with one only while too little was traded, ${num(l.unbuyable)} that could not be bought before the end (locked at the upper limit or not traded), and ${num(l.torn)} across a price that tore apart overnight.`,
    'The further a stock is over the line that ends its trend, and the more it swings, the more easily it gets to +50% before the end, on prices of pure chance too. So winners and failures are compared like for like: pairs about as far over the average with about the same daily range. The middle values in the table are of all of them.',
    `“Strong” is: clear with all ${r.tests} traits judged counted together; the winner higher (or lower) in 60 of 100 such pairs; the same way in both halves of the time; and, for a stock’s own trait, in 55 of 100 pairs set up in the same week too, so that it is not the market in disguise. “Some”: clear alone, 55 of 100 pairs, both halves. Setups come in crowds, so months are drawn again and again ${r.block} in a row with all their setups together.`,
    `Of the market itself there is little to learn from: these setups fall in ${r.markets} separate up and down markets. One turns when the share of stocks above their 50-day average, having been over 60%, falls under 40%, or the other way about.`,
    `Results come from screener.in’s pages, as they are restated today, for ${num(r.withResults[0])} of the companies here; about thirteen quarters each, so growth by the quarter is there for about the last two years only. Yearly figures stand in for the time before, in rows of their own. Companies that have left have none. No growth is worked out from a loss.`,
    'Results count from the day after they came out. Where that day is only estimated, from a jump in volume, they count from the last day the law allows; where none is known, 60 days after a quarter and 120 after a year.',
    'A stock’s industry is today’s, also for the past. Delivery is kept for about a year. No dividends.',
    `The checklist: chosen on setups made a year or more before ${dayWords(r.split)}, as they stood on that day: at most five traits, the surest first, none that says nearly the same as one before it, their round figures chosen on those setups too. So the figures from before flatter it: it was picked for them. The ${num(r.across)} setups of the year between are in neither part.`,
    'All of this was tried on 300 made-up markets where nothing tells what comes next: in 13 a trait was called Strong, and three in ten checklist points held up. With a real trait of moderate size put in, it was called Strong about half the time.',
  ];
}

// ---------------------------------------------------------------- the list

export type SortKey = 'symbol' | 'rise' | 'weeks' | 'setup' | 'top' | 'outcome';
export interface Filter {
  text: string;
  outcome: Outcome | '';
  kind: SetupKind | '';
  year: string;
}
/** The cases asked for, each with its place in the run. */
export function listed(cases: readonly CaseRow[], f: Filter, sort: SortKey, down: boolean): { c: CaseRow; n: number }[] {
  const q = f.text.trim().toUpperCase();
  const out = cases.map((c, n) => ({ c, n })).filter(({ c }) => (!q || c.symbol.includes(q) || (c.sector ?? '').toUpperCase().includes(q)) && (!f.outcome || c.outcome === f.outcome) && (!f.kind || c.setups.includes(f.kind)) && (!f.year || c.setup.startsWith(f.year)));
  const key = (c: CaseRow): string | number => (sort === 'weeks' ? c.weeks[1] : c[sort]);
  const by = (a: string | number, b: string | number) => (a < b ? -1 : a > b ? 1 : 0);
  return out.sort((a, b) => (by(key(a.c), key(b.c)) || by(a.n, b.n)) * (down ? -1 : 1));
}

// ---------------------------------------------------------------- the drawing

/** Round figures between two, three to five of them. */
export function ticks(lo: number, hi: number): number[] {
  const step = 10 ** Math.floor(Math.log10(Math.max(hi - lo, 1e-9) / 3));
  const by = [1, 2, 2.5, 5, 10].map((m) => m * step).find((s) => (hi - lo) / s <= 5) ?? step * 10;
  const out: number[] = [];
  for (let v = Math.ceil(lo / by) * by; v <= hi; v += by) out.push(Number(v.toPrecision(10)));
  return out;
}
/** The same where a price grew several times over: 1, 2 and 5 of each ten. */
export function logTicks(lo: number, hi: number): number[] {
  const out: number[] = [];
  for (let p = 10 ** Math.floor(Math.log10(lo)); p <= hi; p *= 10) for (const m of [1, 2, 5]) if (m * p >= lo && m * p <= hi) out.push(Number((m * p).toPrecision(10)));
  return out;
}
/** A line through the values there are, broken where there is none. */
export function linePath(values: readonly (number | null)[], x: (i: number) => number, y: (v: number) => number): string {
  let on = false;
  return values.map((v, i) => { const m = on ? 'L' : 'M'; on = v !== null; return v === null ? '' : `${m}${x(i).toFixed(1)},${y(v).toFixed(1)}`; }).join('');
}
/** Each growth in the week it came out in. */
export const placed = (s: Pick<Story, 'days'>, g: readonly Growth[]): (Growth & { at: number })[] => g.map((g) => ({ ...g, at: s.days.findIndex((d) => d >= g.day) })).filter((g) => g.at >= 0);
/** The market's weeks beside a story's: by day, or the last before it. */
export function beside(days: readonly string[], market: readonly MarketWeek[]): (MarketWeek | null)[] {
  let i = 0;
  return days.map((d) => {
    // A stock's last day of a week may be before the market's.
    while (i + 1 < market.length && market[i]!.day < d) i++;
    const m = market[i];
    return m && m.day >= d && (Date.parse(m.day) - Date.parse(d)) / 864e5 < 7 ? m : null;
  });
}
export const sourceWords: Record<Growth['source'], string> = { real: 'on the day', estimated: 'day estimated from volume', lag: 'day not known, drawn when due' };
/** What a story's strips are: the quarters' growth where any fell in it, else the years'. Never both. */
export const growthOf = (s: Story): { by: 'quarter' | 'year'; rows: Growth[] } => (s.quarters.length || !s.years.length ? { by: 'quarter', rows: s.quarters } : { by: 'year', rows: s.years });
