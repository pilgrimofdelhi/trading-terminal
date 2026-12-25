/**
 * Edge Lab → Swing plans: the shapes of its answer (crates/edgelab plans/mod.rs
 * works it out) and what it says in plain words, shared by the page and its
 * file. A sentence is said only of what was judged clear; what could be luck is
 * called that. Sentences carry their values apart, for lib/i18n `tlf`. Pure.
 */
import { PLANS, type PlanId } from './exit-trends';
import { type Finding, signedPct } from './trade-analytics';

// ---------------------------------------------------------------- shapes

export type EntryId = 'trend' | 'pullback' | 'doubled' | 'breakout' | 'control';
export type ExitId = 'stop8' | 'stop10' | 'stop15' | 'stop20' | 'trail20' | 'trail30' | 'avg50' | 'avg200' | 'rsi2' | 'target25' | 'target50' | 'half50' | 'time6' | 'time12';
export type Word = 'up' | 'down' | 'luck' | 'few';

export interface Gap {
  gap: number;
  ci90: [number, number] | null;
  halves: [number | null, number | null];
  verdict: Word;
}
export interface SpanRow {
  sessions: number;
  n: number;
  ret: number;
  median: number;
  up: number;
  over: number;
  control: number | null;
  against: Gap | null;
}
export interface EntryRow {
  id: EntryId;
  signals: number;
  unbought: number;
  n: number;
  stocks: number;
  gone: number;
  spans: SpanRow[];
  fall: [number, number] | null;
}
export interface Sum {
  n: number;
  ret: number;
  median: number;
  won: number;
  over: number;
  days: number;
  /** Over NIFTY for each year in the market, percent of the plan. */
  aYear: number;
  worst: number;
  fall: number;
  put: number;
  orders: number;
  stopped: number;
  open: number;
}
export interface Tried extends Sum {
  id: string;
  against: Gap | null;
  fallAgainst?: Gap | null;
}
export interface Step {
  entry: EntryId;
  rows: Tried[];
}
export interface BackRow {
  entry: EntryId;
  exit: ExitId;
  plain: Sum;
  back: Sum;
  again: number;
  against: Gap;
}
export interface Choice {
  entry: EntryId;
  exit: ExitId;
  build: PlanId;
  tried: number;
  learnt: Sum;
  later: Sum;
  control: Sum;
  nifty: Gap;
  random: Gap;
  verdict: 'held' | 'luck' | 'no' | 'few';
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
export interface Traded extends Figures {
  trades: number;
  tradesAYear: number;
  won: number | null;
  invested: number;
  passed: number;
  costs: number;
  idleAYear: number;
  luckAYear: [number, number, number];
  luckFall: [number, number, number];
}
export interface AccountRow {
  id: 'chosen' | 'plain' | 'control';
  entry: EntryId;
  exit: ExitId;
  build: PlanId;
  whole: Traded;
  later: Traded;
}
export interface IndexRow {
  id: 'nifty50' | 'nifty200' | 'nifty500';
  whole: Figures | null;
  later: Figures | null;
}
export interface Earlier {
  from: string;
  to: string;
  stocks: number;
  entries: EntryRow[];
  chosen: Sum | null;
  control: Sum | null;
}
export interface SwingPlans {
  from: string;
  to: string;
  split: string;
  sessions: number;
  stocks: number;
  gone: number;
  liquid: number;
  capital: number;
  risk: number;
  entries: EntryRow[];
  exits: Step[];
  backs: BackRow[];
  builds: Step[];
  choice: Choice | null;
  accounts: AccountRow[];
  indices: IndexRow[];
  earlier: Earlier | null;
}

// ---------------------------------------------------------------- names

export const ENTRIES: Record<EntryId, { name: string; about: string }> = {
  trend: { name: 'New uptrend', about: 'The first close at a 52-week high in 126 sessions, with the 50-day average over a rising 200-day' },
  pullback: { name: 'Pullback in an uptrend', about: 'Over a rising 200-day average and at a 52-week high within 60 sessions: a close back over the 20-day average after a dip to within 3% of the 50-day' },
  doubled: { name: 'Already up 100%', about: 'A 52-week high close at least twice the close of a year before; the first in 63 sessions' },
  breakout: { name: 'Breakout from a tight base', about: 'In the Screener’s VCP or Flat base the day before, then a close over that base’s high with its Pocket pivot’s volume' },
  control: { name: 'Random liquid stocks', about: 'Ten drawn by chance each session from every stock liquid enough that day' },
};
export const EXITS: Record<ExitId, { name: string; about: string }> = {
  stop8: { name: '8% stop', about: 'Sold after a close 8% or more under the price paid; else after 24 months' },
  stop10: { name: '10% stop', about: 'Sold after a close 10% or more under the price paid; else after 24 months' },
  stop15: { name: '15% stop', about: 'Sold after a close 15% or more under the price paid; else after 24 months. What the others are compared with' },
  stop20: { name: '20% stop', about: 'Sold after a close 20% or more under the price paid; else after 24 months' },
  trail20: { name: '20% trailing stop', about: 'Sold after a close 20% or more under the highest close since the buy' },
  trail30: { name: '30% trailing stop', about: 'Sold after a close 30% or more under the highest close since the buy' },
  avg50: { name: 'Under the 50-day average', about: 'Sold after a close under the 50-day average, once there has been one over it since the buy; with a 15% stop' },
  avg200: { name: 'Under the 200-day average', about: 'Sold after a close under the 200-day average, once there has been one over it since the buy; with a 15% stop' },
  rsi2: { name: 'Weekly RSI at 80, second time', about: 'Sold after the second week at an RSI of 80 within 9 weeks of the first; with a 15% stop' },
  target25: { name: 'Target +25%', about: 'All sold after a close 25% or more over the price paid; with a 15% stop' },
  target50: { name: 'Target +50%', about: 'All sold after a close 50% or more over the price paid; with a 15% stop' },
  half50: { name: 'Half at +50%, rest trails 30%', about: 'Half sold after a close 50% over the price paid, the rest after one 30% under the highest close; a 15% stop until then' },
  time6: { name: 'After 6 months', about: 'Sold after 126 sessions; with a 15% stop' },
  time12: { name: 'After 12 months', about: 'Sold after 252 sessions; with a 15% stop' },
};
/** The same in a sentence: what is bought, and when it is sold. */
const BUYS: Record<EntryId, string> = { trend: 'a new uptrend', pullback: 'a pullback in an uptrend', doubled: 'a stock already up 100%', breakout: 'a breakout from a tight base', control: 'random liquid stocks' };
const SELLS: Record<ExitId, string> = {
  stop8: 'at an 8% stop', stop10: 'at a 10% stop', stop15: 'at a 15% stop', stop20: 'at a 20% stop', trail20: 'at a 20% trailing stop', trail30: 'at a 30% trailing stop',
  avg50: 'under the 50-day average', avg200: 'under the 200-day average', rsi2: 'at weekly RSI 80 a second time', target25: 'at +25%', target50: 'at +50%',
  half50: 'half at +50% and the rest at a 30% trailing stop', time6: 'after 6 months', time12: 'after 12 months',
};
export const BUILDS = PLANS;
export const ACCOUNTS: Record<AccountRow['id'], { name: string; about: string }> = {
  chosen: { name: 'The plan chosen', about: 'The best entry, exit and way of building over the first part of the time' },
  plain: { name: 'A plain one', about: 'New uptrend, all at once, a 15% stop and the 200-day average: chosen by nobody' },
  control: { name: 'Random stocks', about: 'Random liquid stocks, traded by the chosen plan’s exit and way of building: the middle one of 200 draws' },
};
export const INDICES: Record<IndexRow['id'], string> = { nifty50: 'NIFTY 50', nifty200: 'NIFTY 200', nifty500: 'NIFTY 500' };
export const WORDS: Record<Word, string> = { up: 'Clearly better', down: 'Clearly worse', luck: 'Could be luck', few: 'Too few to judge' };
export const FALLS: Record<Word, string> = { up: 'Clearly larger', down: 'Clearly smaller', luck: 'Could be luck', few: 'Too few to judge' };
/** The one choice checked later: `down` there says only that it was not ahead. */
export const CHECKED: Record<Word, string> = { ...WORDS, down: 'Not ahead' };

// ---------------------------------------------------------------- words

export const points = (v: number | null | undefined) => (v === null || v === undefined ? '–' : signedPct(v).replace('%', ''));
const one = (v: number) => `${v.toFixed(1)}%`;
const mean = (l: number[]) => (l.length ? l.reduce((a, b) => a + b, 0) / l.length : 0);
const lower = (s: string) => s.charAt(0).toLowerCase() + s.slice(1);
const planName = (c: { entry: EntryId; exit: ExitId; build: PlanId }) => `buy ${BUYS[c.entry]}, ${lower(BUILDS[c.build].name)}, and sell ${SELLS[c.exit]}`;
const MONTH = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'June', 'July', 'Aug', 'Sept', 'Oct', 'Nov', 'Dec'];
/** `2023-03-07` as 7 Mar 2023. */
const day = (d: string) => `${Number(d.slice(8))} ${MONTH[Number(d.slice(5, 7)) - 1]} ${d.slice(0, 4)}`;
const four = (p: SwingPlans) => p.entries.filter((e) => e.id !== 'control');

/** The first line: whether what looked best held up. */
export function headline(p: SwingPlans): Finding {
  const c = p.choice;
  if (!c || c.verdict === 'few') return { text: 'Too little history here to choose a plan and then check it: the tables below only describe what happened.', values: [] };
  if (c.verdict === 'held') return { text: 'One plan held up: {0}. It was chosen on the time before {1} alone, and after it again clearly beat both NIFTY 50 and random stocks.', values: [planName(c), day(p.split)] };
  if (c.verdict === 'luck') return { text: 'Nothing here is proven. The plan that looked best before {0} was ahead afterwards too, but by no more than luck could give.', values: [day(p.split)] };
  const lost = [c.nifty.gap <= 0 ? 'NIFTY 50' : '', c.random.gap <= 0 ? 'random liquid stocks' : ''].filter(Boolean).join(' and ');
  return { text: 'Nothing here held up. The plan that looked best before {0} did no better afterwards than {1}.', values: [day(p.split), lost] };
}

/** The five lines under it: entry, exit, buying back, lump sum or daily, and the later years as an account. */
export function answers(p: SwingPlans): { title: string; say: Finding }[] {
  const out: { title: string; say: Finding }[] = [];
  const spans = four(p).flatMap((e) => e.spans.map((s) => ({ e, s })));
  // Each entry once, by the longest span it is clear over, one way or the other.
  const longest = four(p).flatMap((e) => [...e.spans].reverse().filter((x) => x.against?.verdict === 'up' || x.against?.verdict === 'down').slice(0, 1).map((x) => ({ e, s: x })));
  const clear = (w: Word) => longest.filter((x) => x.s.against!.verdict === w).map((x) => `${lower(ENTRIES[x.e.id].name)} (${points(x.s.against!.gap)} points after ${x.s.sessions / 21} months)`).join(', ');
  const [better, worse] = [clear('up'), clear('down')];
  out.push({
    title: 'Which entry',
    say: spans.every((x) => x.s.against?.verdict === 'few')
      ? { text: 'Too few of any entry to tell it from random stocks.', values: [] }
      : better
        ? { text: worse ? 'Clearly better than random liquid stocks bought the same days: {0}. Clearly worse: {1}.' : 'Clearly better than random liquid stocks bought the same days: {0}. The others could be luck.', values: worse ? [better, worse] : [better] }
        : { text: worse ? 'None of the four did clearly better than random liquid stocks bought the same days. Clearly worse: {0}.' : 'None of the four did clearly better than random liquid stocks bought the same days: what they made could be the market’s, or luck.', values: worse ? [worse] : [] },
  });
  const steps = p.exits.filter((s) => s.entry !== 'control');
  const exits = (w: Word) => {
    const found = (Object.keys(EXITS) as ExitId[])
      .map((id) => ({ id, n: steps.filter((s) => s.rows.find((r) => r.id === id)?.against?.verdict === w).length }))
      .filter((x) => x.n)
      .sort((a, b) => b.n - a.n);
    // Those clear after more than one entry; where there are none, the rest.
    const most = found.filter((x) => x.n > 1);
    return (most.length ? most : found).map((x) => `${lower(EXITS[x.id].name)} (${x.n} of ${steps.length} entries)`).join(', ');
  };
  const [up, down] = [exits('up'), exits('down')];
  out.push({
    title: 'Which exit',
    say: up || down ? { text: `Against a plain 15% stop, for each year in the market.${up ? ' Clearly better: {0}.' : ' Clearly better: none.'}${down ? ` Clearly worse: {${up ? 1 : 0}}.` : ''}`, values: [up, down].filter(Boolean) } : { text: 'None of the thirteen others was clearly better or worse than a plain 15% stop: how it is sold mattered less than luck.', values: [] },
  });
  const [helped, cost] = [p.backs.filter((b) => b.against.verdict === 'up').length, p.backs.filter((b) => b.against.verdict === 'down').length];
  const gap = points(mean(p.backs.map((b) => b.against.gap)));
  out.push({
    title: 'Buying back after a stop',
    say: helped > p.backs.length / 2 && !cost
      ? { text: 'It helped, clearly in {0} of {1} cases: {2} points of the plan a trade on average.', values: [helped, p.backs.length, gap] }
      : cost > p.backs.length / 2 && !helped
        ? { text: 'It cost money, clearly in {0} of {1} cases: {2} points of the plan a trade on average.', values: [cost, p.backs.length, gap] }
        : helped || cost
          ? { text: 'No difference to count on: {0} points of the plan a trade on average, clearly better in {1} of {2} cases and clearly worse in {3}.', values: [gap, helped, p.backs.length, cost] }
          : { text: 'No clear difference: {0} points of the plan a trade on average, which could be luck.', values: [gap] },
  });
  const ways = p.builds.filter((s) => s.entry !== 'control');
  const daily = ways.flatMap((s) => s.rows.filter((r) => r.id === 'daily'));
  const count = (f: (r: Tried) => boolean) => daily.filter(f).length;
  const [less, more, calmer] = [count((r) => r.against?.verdict === 'down'), count((r) => r.against?.verdict === 'up'), count((r) => r.fallAgainst?.verdict === 'down')];
  const [g, f] = [points(mean(daily.map((r) => r.against?.gap ?? 0))), points(mean(daily.map((r) => r.fallAgainst?.gap ?? 0)))];
  const risk = calmer ? ' Its worst fall was clearly smaller after {1} of 4 entries ({2} points).' : ' Its worst fall was not clearly smaller.';
  out.push({
    title: 'Lump sum or daily buying',
    say: less || more
      ? { text: `Buying every day for 40 sessions made clearly ${less >= more ? 'less' : 'more'} than one lump sum after {0} of 4 entries (${g} points of the plan on average).${risk}`, values: calmer ? [Math.max(less, more), calmer, f] : [Math.max(less, more)] }
      : { text: `No clear difference in what they made (${g} points of the plan for daily buying, which could be luck).${risk.replace('{1}', '{0}').replace('{2}', '{1}')}`, values: calmer ? [calmer, f] : [] },
  });
  const [mine, index] = [p.accounts.find((a) => a.id === 'chosen'), p.indices.find((i) => i.id === 'nifty50')?.later];
  out.push({
    title: 'As a real account, in the later years',
    say: mine && index
      ? { text: 'The plan chosen ({0}) made {1} a year from {2} to {3}, against NIFTY 50’s {4}; its worst fall was {5}, NIFTY’s {6}.', values: [planName(mine), signedPct(mine.later.aYear), day(mine.later.from), day(mine.later.to), signedPct(index.aYear), one(mine.later.fall), one(index.fall)] }
      : { text: 'No plan could be chosen, so none was traded.', values: [] },
  });
  return out;
}

/** What it suggests, at most four lines, each from a figure judged clear; none where all could be luck. */
export function suggestions(p: SwingPlans): Finding[] {
  const out: Finding[] = [];
  const c = p.choice;
  const [mine, index] = [p.accounts.find((a) => a.id === 'chosen')?.later, p.indices.find((i) => i.id === 'nifty50')?.later];
  // Clear trade by trade, and in an account that could not take them all.
  if (c?.verdict === 'held' && mine && index && mine.aYear > index.aYear) out.push({ text: 'Try the plan that held up, small at first: {0}. After {1} it made {2} points over NIFTY 50 for each year in the market.', values: [planName(c), day(p.split), points(c.nifty.gap)] });
  // What he buys, by name.
  const doubled = p.entries.find((e) => e.id === 'doubled')?.spans.filter((s) => s.against?.verdict === 'up' || s.against?.verdict === 'down').at(-1);
  if (doubled?.against)
    out.push({
      text: doubled.against.verdict === 'up' ? 'Buying stocks already up 100% was not too late: {0} points better than random stocks after {1} months.' : 'Be slower to buy stocks already up 100% in a year: they did {0} points worse than random stocks after {1} months.',
      values: [points(doubled.against.gap).replace('−', '').replace('+', ''), doubled.sessions / 21],
    });
  const steps = p.exits.filter((s) => s.entry !== 'control');
  const tight = (['stop8', 'stop10'] as const).flatMap((id) => steps.flatMap((s) => s.rows.filter((r) => r.id === id && (r.against?.verdict === 'up' || r.against?.verdict === 'down'))));
  const kinds = new Set(tight.map((r) => r.against!.verdict));
  // What was clear in at least half of the cases, one way only.
  if (tight.length >= 4 && kinds.size === 1)
    out.push({
      text: kinds.has('down') ? 'A first stop of 8% to 10% was too tight: it made clearly less than one of 15% in {0} of 8 cases, by {1} points for each year in the market.' : 'A first stop of 8% to 10% is worth keeping: it made clearly more than one of 15% in {0} of 8 cases, by {1} points for each year in the market.',
      values: [tight.length, Math.abs(mean(tight.map((r) => r.against!.gap))).toFixed(1)],
    });
  const back = p.backs.filter((b) => b.against.verdict === 'up' || b.against.verdict === 'down');
  if (back.length && back.length * 2 >= p.backs.length && new Set(back.map((b) => b.against.verdict)).size === 1)
    out.push({ text: back[0]!.against.verdict === 'up' ? 'After a stop, buy back once if it closes over your first price: that added {0} points of the plan a trade.' : 'After a stop, do not buy back just because it closes over your first price: that lost {0} points of the plan a trade.', values: [Math.abs(mean(back.map((b) => b.against.gap))).toFixed(1)] });
  const ways = p.builds.filter((s) => s.entry !== 'control').flatMap((s) => s.rows.filter((r) => r.id === 'daily'));
  const less = ways.filter((r) => r.against?.verdict === 'down');
  const calmer = ways.filter((r) => r.fallAgainst?.verdict === 'down');
  if (less.length && less.length * 2 >= ways.length && !ways.some((r) => r.against?.verdict === 'up'))
    out.push({ text: calmer.length ? 'Buy daily to be calmer, not to earn more: it made {0} points of the plan less than one lump sum, and fell {1} points less.' : 'Prefer one lump sum to 40 days of small buys: the small buys made {0} points of the plan less.', values: calmer.length ? [Math.abs(mean(less.map((r) => r.against!.gap))).toFixed(1), Math.abs(mean(calmer.map((r) => r.fallAgainst!.gap))).toFixed(1)] : [Math.abs(mean(less.map((r) => r.against!.gap))).toFixed(1)] });
  return out.slice(0, 4);
}

/** What the test did, and cannot tell: the page's last fold and the file's head. */
export const notes = (p: SwingPlans): string[] => [
  `Every company listed on NSE and those that have left it since ${p.from}: ${p.stocks.toLocaleString('en-IN')} in all, ${p.gone.toLocaleString('en-IN')} of them gone, valued out at their last close; ${p.liquid.toLocaleString('en-IN')} were ever liquid enough. A stock counts on days it had traded ₹10 crore a day over the 20 before.`,
  'An entry needs up to a year and a half of prices, so the first are about that long after the start.',
  'All is decided on a close and done at the next open. A stock locked at its limit all day, or not traded, waits for the next day it can be dealt in. Slippage a side is 0.1% for stocks trading ₹100 crore a day, up to 1% for those under ₹5 crore, and each order pays delivery charges.',
  '“For each year in the market” is what the money made over NIFTY 50, in percent of the plan, divided by the time it was in: an exit that holds longer does not lead for that alone.',
  `The best entry, exit and way of building was chosen on the first 60% of the time, as it stood on its last day, and looked at once after ${p.split}. The other tables describe the whole time.`,
  '“Clearly” means: months drawn again and again in blocks as long as a trade is held, every comparison of a table counted, and the same in both halves of the time. A plan holds up only if it clearly beats both NIFTY 50 and random stocks in the later part.',
  `The account starts with ₹${p.capital.toLocaleString('en-IN')}, risks ${p.risk}% of itself on each position, holds ten at most and a fifth of itself in one, counts shares in fractions, and takes the strongest signals first when there are more than places. Idle cash earns nothing.`,
  'Neither the stocks nor the indices have dividends in them. NIFTY 50’s were about 1.3% a year.',
];
