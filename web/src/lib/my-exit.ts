/**
 * Edge Lab → My exit plan: the shapes of its answer (crates/edgelab
 * plans/mine.rs works it out) and what it says in plain words, shared by the
 * page and its file. No row is picked as the best: what was judged clear is
 * said, the rest is called what it may be, luck. Pure.
 */
import { type Gap, type IndexRow, points, type Word } from './swing-plans';
import { type Finding, signedPct } from './trade-analytics';

// ---------------------------------------------------------------- shapes

/** The same trades over a part of the time: how many a list, and their averages. */
export interface Side {
  n: number;
  won: number;
  ret: number;
  over: number;
  aYear: number;
}
export interface PlanRow {
  /** `day3` … `day15`, `close3` …, `from10_3` …, `from20_3` …, `after50_3` …, `avg200`, `avg50`, `trail20`, `time12`. */
  id: string;
  trades: number;
  all: Side;
  before: Side;
  after: Side;
  random: Side;
  gain: number | null;
  loss: number | null;
  median: number;
  worst: number;
  /** The average with the trades left out for a torn price; an answer from before they were has none. */
  withTorn?: number;
  lists: [number, number];
  days: number;
  cost: number;
  stopped: number;
  wait: number | null;
  soon: number;
  hit40: number;
  hit50: number;
  losing: [number, number];
  big: number;
  back: [number, number] | null;
  best: number | null;
  kept: number | null;
  round: number;
  missed: number | null;
  early: number | null;
  tooEarly: number | null;
  both: number;
  open: number;
  nifty: Gap;
  againstRandom: Gap;
  against200: Gap | null;
  againstClose: Gap | null;
  againstPlan: Gap | null;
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
export interface PlanAccount {
  id: string;
  risk: number;
  size: number;
  taken: number;
  lost: number | null;
  capped: boolean;
  whole: Lists;
  later: Lists;
}
export interface ExitPlan {
  from: string;
  to: string;
  split: string;
  looked: boolean;
  sessions: number;
  stocks: number;
  gone: number;
  liquid: number;
  qualified: number;
  lists: number;
  drawn: number;
  unbought: number;
  leftOut?: number;
  torn?: Torn[];
  capital: number;
  rows: PlanRow[];
  accounts: PlanAccount[];
  indices: IndexRow[];
}

// ---------------------------------------------------------------- names

export const STOPS = [3, 4, 5, 6, 8, 10, 15] as const;
/** The owner's own four; the rest are there to compare. */
export const HIS = [3, 4, 5, 6] as const;
export type When = 'day' | 'from10_' | 'from20_' | 'after50_';
export const WHENS: Record<When, { name: string; about: string }> = {
  day: { name: 'From the buy: your plan', about: 'A close under the 50-day average sells whatever is held, from the day bought' },
  from10_: { name: 'Once 10% up', about: 'The 50-day rule begins once the stock has been 10% over your price in the day' },
  from20_: { name: 'Once 20% up', about: 'The 50-day rule begins once the stock has been 20% over your price in the day' },
  after50_: { name: 'Only after +50%', about: 'The 50-day rule begins once both targets are sold; until then only the stop protects' },
};
export const OTHERS: Record<string, { name: string; about: string }> = {
  avg200: { name: 'Under the 200-day average', about: 'All sold after a close under the 200-day average, with a 15% stop on the close: as in Swing plans' },
  avg50: { name: 'Under the 50-day average', about: 'All sold after a close under the 50-day average once there has been one over it, with a 15% stop on the close; no targets' },
  trail20: { name: '20% trailing stop', about: 'All sold after a close 20% under the highest close since the buy' },
  time12: { name: 'Held 12 months', about: 'All sold after 252 sessions, with a 15% stop on the close' },
};
export const rowOf = (p: ExitPlan, id: string): PlanRow | undefined => p.rows.find((r) => r.id === id);
export const rowsOf = (p: ExitPlan, ids: readonly string[]): PlanRow[] => ids.flatMap((id) => rowOf(p, id) ?? []);
export function nameOf(id: string): string {
  const [, kind, stop] = /^(day|close|from10_|from20_|after50_)(\d+)$/.exec(id) ?? [];
  if (!kind) return OTHERS[id]?.name ?? id;
  return kind === 'day' ? `Your plan, ${stop}% stop` : kind === 'close' ? `Your plan, ${stop}% stop on the close` : `50-day rule ${WHENS[kind as When].name.toLowerCase()}, ${stop}% stop`;
}

export const ENTRY = 'A strong stock in an uptrend: over its 50-day average, that over the 150-day and over a rising 200-day, at least 30% over its 52-week low and within 25% of its high, and stronger over the past year than about 80 of every 100 liquid stocks. It is the Screener’s Trend template with an RS rating of 80 or more.';
export const EXIT = 'Your exit: a stop on all the shares; 25% sold at +40% and 25% at +50%; and whatever is held sold at the next open after a close under the 50-day average, from the buy on.';

// ---------------------------------------------------------------- words

const list = (l: readonly string[]) => (l.length < 2 ? (l[0] ?? '') : `${l.slice(0, -1).join(', ')} and ${l.at(-1)}`);
const MONTH = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'June', 'July', 'Aug', 'Sept', 'Oct', 'Nov', 'Dec'];
export const dayWords = (d: string) => `${Number(d.slice(8))} ${MONTH[Number(d.slice(5, 7)) - 1]} ${d.slice(0, 4)}`;
const whole = (v: number | null | undefined) => (v === null || v === undefined ? '–' : `${Math.round(v)}%`);
const one = (v: number) => `${v.toFixed(1)}%`;
const mean = (l: number[]) => (l.length ? l.reduce((a, b) => a + b, 0) / l.length : 0);
const his = (p: ExitPlan) => HIS.flatMap((s) => { const r = rowOf(p, `day${s}`); return r ? [{ s, r }] : []; });
const stops = (l: { s: number }[]) => `${list(l.map((x) => `${x.s}%`))}`;
const count = (l: (Gap | null | undefined)[], w: Word) => l.filter((g) => g?.verdict === w).length;
const each = (l: { s: number; r: PlanRow }[], f: (r: PlanRow) => string) => l.map((x) => `${f(x.r)} (${x.s}%)`).join(', ');
/** From the least to the most of them, or the one. */
const span = (l: number[]) => (Math.round(Math.min(...l)) === Math.round(Math.max(...l)) ? whole(l[0]) : `${Math.round(Math.min(...l))}% to ${whole(Math.max(...l))}`);

const range = (l: number[]) => { const [a, b] = [signedPct(Math.min(...l)), signedPct(Math.max(...l))]; return a === b ? a : `${a} to ${b}`; };
const days = (l: number[]) => { const [a, b] = [Math.round(Math.min(...l)), Math.round(Math.max(...l))]; return a === b ? String(a) : `${a} to ${b}`; };

/** The first line. Clear means against both NIFTY 50 and random stocks; and even then no more than it is. */
export function headline(p: ExitPlan): Finding {
  const all = his(p);
  if (!all.length || all.every((x) => x.r.nifty.verdict === 'few')) return { text: 'Too few trades in too few separate stretches of time to judge your exit plan: the tables only describe what happened.', values: [] };
  const over = all.filter((x) => x.r.nifty.verdict === 'up');
  const both = over.filter((x) => x.r.againstRandom.verdict === 'up');
  const under = all.filter((x) => x.r.nifty.verdict === 'down');
  if (both.length) return { text: 'With a stop of {0} your plan clearly beat both NIFTY 50 and random stocks sold the same way. That is a good sign and not proof: these years had been looked at before.', values: [stops(both)] };
  if (over.length) return { text: 'With a stop of {0} your plan clearly beat NIFTY 50, but not random stocks sold the same way: choosing strong stocks is not shown to have helped.', values: [stops(over)] };
  if (under.length === all.length) return { text: 'With each of your four stops the plan clearly did worse than NIFTY 50.', values: [] };
  if (under.length) return { text: 'Your plan is not shown to beat NIFTY 50 with any of the four stops, and with {0} it clearly did worse.', values: [stops(under)] };
  return { text: 'Your plan is not shown to beat NIFTY 50 with any of the four stops: what it made or lost against it could be luck.', values: [] };
}

export function answers(p: ExitPlan): { title: string; say: Finding }[] {
  const all = his(p);
  if (!all.length) return [];
  const out: { title: string; say: Finding }[] = [];
  out.push({
    title: 'Your four stops',
    say: { text: 'Average result a trade after costs: {0}. Stopped out: {1}. They are the same trades, so small gaps between the stops mean nothing.', values: [each(all, (r) => signedPct(r.all.ret)), each(all, (r) => whole(r.stopped))] },
  });
  const [slow, fifty, trail] = ['avg200', 'avg50', 'trail20'].map((id) => rowOf(p, id));
  const mine = all.flatMap((x) => (x.r.back ? [x.r.back[0]] : []));
  if (slow?.back && mine.length) {
    const v = all.map((x) => x.r.against200);
    const [up, down] = [count(v, 'up'), count(v, 'down')];
    out.push({
      title: 'Is the 200-day average too late',
      say: {
        text: `Of the trades that had been up 20% or more, the middle one gave back {0} of its best gain when sold under the 200-day average, and {1} when sold by your plan (50-day average alone {2}, 20% trailing stop {3}). For each year in the market your plan was ${up ? 'clearly better than the 200-day with {4} of the 4 stops' : down ? 'clearly worse than the 200-day with {4} of the 4 stops' : 'not clearly better or worse than the 200-day'}. A trade made {{A}} on average in {{B}} days under the 200-day, and {{C}} in {{D}} under your plan: a longer hold can make more a trade and less for the time.`.replace('{{A}}', signedPct(slow.all.ret)).replace('{{B}}', String(Math.round(slow.days))).replace('{{C}}', range(all.map((x) => x.r.all.ret))).replace('{{D}}', days(all.map((x) => x.r.days))),
        values: [whole(slow.back[0]), span(mine), whole(fifty?.back?.[0]), whole(trail?.back?.[0]), ...(up || down ? [up || down] : [])],
      },
    });
  }
  const later = p.rows.filter((r) => r.againstPlan);
  const [better, worse] = [count(later.map((r) => r.againstPlan), 'up'), count(later.map((r) => r.againstPlan), 'down')];
  const early = all.flatMap((x) => (x.r.tooEarly === null ? [] : [x.r.tooEarly]));
  out.push({
    title: 'Round trips, or closing early',
    say: {
      text: `The 50-day rule sold {0} of your trades before +40%${early.length ? '; of those, {1} were over +40% within a year (closed too early)' : ''}. {2} had been 20% up and still ended at a loss. With a 5% stop a trade made {6} on average with the rule from the buy, {7} once 10% up, {8} once 20% up and {9} only after +50%, holding longer each time. For each year in the market, later was clearly better in {3} of {4} cases and clearly worse in {5}; the rest could be luck.`,
      values: [span(all.map((x) => x.r.early ?? 0)), early.length ? span(early) : '', one(mean(all.map((x) => x.r.round))), better, later.length, worse, ...(Object.keys(WHENS) as When[]).map((w) => signedPct(rowOf(p, `${w}5`)?.all.ret ?? null))],
    },
  });
  const close = all.map((x) => x.r.againstClose);
  out.push({
    title: 'The stop in the day, or on the close',
    say: { text: 'Selling when the stop is touched instead of waiting for the close: {0} points a trade. Clearly better with {1} of the 4 stops, clearly worse with {2}.', values: [each(all, (r) => points(r.againstClose?.gap)), count(close, 'up'), count(close, 'down')] },
  });
  const wide = rowOf(p, 'day15');
  if (all.some((x) => x.r.missed !== null))
    out.push({ title: 'What the tight stops missed', say: { text: 'Stocks that were over +40% within a year of being stopped out: {0}{1}.', values: [each(all, (r) => whole(r.missed)), wide?.missed != null ? `; with a 15% stop ${whole(wide.missed)}` : ''] } });
  const accounts = p.accounts.filter((a) => a.risk === 1 && a.id.startsWith('day'));
  const index = p.indices.find((i) => i.id === 'nifty50')?.later;
  const capped = accounts.filter((a) => a.capped);
  if (accounts.length && index)
    out.push({
      title: 'As an account, in the later part',
      say: {
        text: `The middle one of {0} lists of trades made {1} a year from {2}, against NIFTY 50’s {3}; its worst fall was {4}, NIFTY’s {5}.${capped.length ? ' With a stop of {6} the limit of a fifth in one stock sets the size, so a position risked {7} of the account and not 1%.' : ''}`,
        values: [p.lists, accounts.map((a) => `${signedPct(a.later.aYear[1])} (${a.id.slice(3)}%)`).join(', '), dayWords(p.split), signedPct(index.aYear), accounts.map((a) => `${one(a.later.fall[1])} (${a.id.slice(3)}%)`).join(', '), one(index.fall), ...(capped.length ? [list(capped.map((a) => `${a.id.slice(3)}%`)), list(capped.map((a) => `${a.taken.toFixed(1)}%`))] : [])],
      },
    });
  out.push({
    title: 'How far to trust it',
    say: p.looked
      ? { text: 'The time after {0} was already looked at once, in the Swing plans test, before this plan was written. It is no clean check here, so nothing in this result is proof of what comes next.', values: [dayWords(p.split)] }
      : { text: 'All of these years were known when the plan was written, so nothing in this result is proof of what comes next.', values: [] },
  });
  return out;
}

/** What leaving out the torn prices did to the averages the first version told. */
export function changed(p: ExitPlan): Finding {
  const l = p.rows.flatMap((r) => (r.withTorn === undefined ? [] : [{ r, by: r.all.ret - r.withTorn }]));
  const most = l.reduce<(typeof l)[number] | null>((a, x) => (a && Math.abs(a.by) >= Math.abs(x.by) ? a : x), null);
  if (!most || Math.abs(most.by) < 0.005) return { text: 'The first version of this test kept such trades. Leaving them out changes no row’s average.', values: [] };
  return { text: 'The first version of this test kept such trades, so its figures differ from these. Leaving them out moves the average of a row by up to {0} points: {1}, from {2} to {3}.', values: [points2(most.by), nameOf(most.r.id), two(most.r.withTorn!), two(most.r.all.ret)] };
}
const two = (v: number) => `${v < 0 ? '−' : '+'}${Math.abs(v).toFixed(2)}%`;
const points2 = (v: number) => Math.abs(v).toFixed(2);

export const notes = (p: ExitPlan): string[] => [
  ENTRY,
  `Your day of buying is your own judgement, so none was made up: ${p.lists} lists of trades were drawn by chance. In each, every second session one of the stocks that qualified (${Math.round(p.qualified)} on an average day) was bought at the next open; a stock drawn was not drawn again for a year. About ${Math.round(p.drawn)} trades a list. Beside each, a random liquid stock was bought the same day and sold the same way; one already under its 50-day average is soon sold.`,
  EXIT,
  'The stop is for all the shares and is never moved. Touched in the day, it sells at the stop, or at the open if the day opened under it, less slippage. The day of the buy counts whole, as it is bought at the open. A stock locked at its lower limit is sold at the open of the first day it can be.',
  'A target is a limit order: it sells at its price, or at the open if the day opened over it. A day that touched both the stop and a target is taken as the stop first; how often is in the table.',
  'The 200-day, 50-day, trailing and 12-month exits are the Swing plans’ own, with a 15% stop decided on the close (the trailing stop is its own). Everything is sold after 24 months.',
  `Every company listed on NSE and those that have left it since ${p.from}: ${p.stocks.toLocaleString('en-IN')} in all, ${p.gone.toLocaleString('en-IN')} of them gone, valued at their last close; ${p.liquid.toLocaleString('en-IN')} were ever liquid enough (₹10 crore a day). ${p.unbought} trades drawn could not be bought in ten days.`,
  ...(p.torn ? [`Trades across a price that tore apart overnight, over 40% down or two thirds up from the close before with no split, bonus or demerger known, are left out of every row: ${(p.leftOut ?? 0).toLocaleString('en-IN')}. The first version of this test kept them.`] : []),
  'Costs are delivery charges and slippage of 0.1% to 1% a side by how much the stock trades; a limit order pays no slippage. Neither the stocks nor the indices have dividends in them.',
  '“For each year in the market” is what the money made over NIFTY 50 on the same days, divided by the time it was in. “Clearly” means: months drawn again and again in blocks, every comparison on this page counted together, and the same in both halves of the time. With so many comparisons only large and steady differences pass, so “could be luck” does not mean there is none.',
  `An account starts with ₹${p.capital.toLocaleString('en-IN')}, holds ten at most and a fifth of itself in one, counts shares in fractions, and idle cash earns nothing. Money from a sale in the day is there the next day.`,
];
