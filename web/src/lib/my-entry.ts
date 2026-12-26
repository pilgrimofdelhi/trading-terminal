/**
 * Edge Lab → My entry and exit: the shapes of its answer (crates/edgelab
 * plans/setups.rs works it out) and what it says in plain words, shared by the
 * page and its file. The main setup was named before any result and is told
 * first; no row is picked for how it did. Pure.
 */
import { dayWords, ENTRY, type Gap, type IndexRow, type Lists, points, type Side, type Torn, type Word } from './studies';
import { type Finding, signedPct } from './trade-analytics';

// ---------------------------------------------------------------- shapes

export type SetupId = 'main' | 'near20' | 'tight' | 'flag' | 'vcp';
export type TriggerId = 'inside' | 'breakout';
export type WayId = 'day3' | 'day4' | 'day5' | 'day6' | 'low' | 'trail' | 'avg200';

export interface SetupCount {
  id: SetupId;
  signals: number;
  stocks: number;
  inside: number;
  breakout: number;
  distance: [number | null, number | null];
  tooWide: [number, number];
}
export interface EntryRow {
  setup: SetupId;
  trigger: TriggerId;
  exit: WayId;
  trades: number;
  all: Side;
  before: Side;
  after: Side;
  random: Side;
  gain: number | null;
  loss: number | null;
  median: number;
  worst: number;
  days: number;
  cost: number;
  stopped: number;
  soon: number;
  missed: number | null;
  randomSoon: number;
  randomMissed: number | null;
  hit40: number;
  round: number;
  back: number | null;
  /** Stopped on a breakout's own day by its low; and the average and early stop-outs had that low come before the buy. */
  unsure: number;
  kindRet: number | null;
  kindSoon: number | null;
  open: number;
  againstRandom: Gap;
  nifty: Gap | null;
  sooner: Gap | null;
}
export interface EntryAccount {
  trigger: TriggerId;
  exit: WayId;
  risk: number;
  size: number;
  taken: number;
  whole: Lists;
  later: Lists;
}
export interface EntryPlan {
  from: string;
  to: string;
  split: string;
  looked: boolean;
  sessions: number;
  stocks: number;
  gone: number;
  liquid: number;
  shapeDays: number;
  randomDays: number;
  setups: SetupCount[];
  leftOut: number;
  torn: Torn[];
  capital: number;
  orders: number;
  tests: number;
  rows: EntryRow[];
  accounts: EntryAccount[];
  indices: IndexRow[];
}

// ---------------------------------------------------------------- names

export const SETUPS: Record<SetupId, { name: string; about: string }> = {
  main: { name: 'Compression near the 20-day', about: 'The main setup, chosen before the test: a tight range, a flag or base, or a VCP, near the 20-day average' },
  near20: { name: 'Near the 20-day', about: 'The 20-day average is rising over 5 sessions and the close is within half an average day’s range of it. In the last 15 sessions, a close was more than a full day’s range above it.' },
  tight: { name: 'Tight range', about: 'The Screener’s Tight range: 10 days within 6%, above the 50-day average. The average daily range over those 10 days is at most 0.8× that of the 50 days before.' },
  flag: { name: 'Flag or base', about: 'The Screener’s Bull flag, High tight flag or Flat base' },
  vcp: { name: 'VCP', about: 'The Screener’s VCP: three price ranges, each tighter than the last, with volume drying up near the pivot' },
};
export const TRIGGERS: Record<TriggerId, { name: string; about: string }> = {
  inside: { name: 'Inside', about: 'Buys at the next open after the first close that meets the setup' },
  breakout: { name: 'Breakout', about: 'Places a buy stop above the setup’s high for 10 sessions, cancelled after a close below its low. It fills at that high, or at the open if the open is higher.' },
};
export const WAYS: Record<WayId, { name: string; about: string }> = {
  day3: { name: 'Your plan, 3% stop', about: 'Uses a stop that triggers during the day. Sells 25% at +40%, 25% at +50% and the rest on a close below the 50-day average.' },
  day4: { name: 'Your plan, 4% stop', about: 'Your plan with a 4% stop' },
  day5: { name: 'Your plan, 5% stop', about: 'Your plan with a 5% stop' },
  day6: { name: 'Your plan, 6% stop', about: 'Your plan with a 6% stop' },
  low: { name: 'Your plan, stop under the setup', about: 'Places the stop just below the setup’s low. Trades where that is more than 10% away are left out of this row. Random-day trades use a stop at about the same distance.' },
  trail: { name: '20% trailing stop', about: 'Sells after a close 20% below the highest close since the buy, or 15% below the price paid' },
  avg200: { name: 'Under the 200-day average', about: 'Sells after a close below the 200-day average, or 15% below the price paid' },
};
const TIGHT = ['day3', 'day4', 'day5', 'day6'] as const;

export const rowsOf = (p: EntryPlan, setup: SetupId, trigger: TriggerId): EntryRow[] => p.rows.filter((r) => r.setup === setup && r.trigger === trigger);

// ---------------------------------------------------------------- words

const list = (l: readonly string[]) => (l.length < 2 ? (l[0] ?? '') : `${l.slice(0, -1).join(', ')} and ${l.at(-1)}`);
const lower = (s: string) => (/^[A-Z]{2}/.test(s) ? s : s.charAt(0).toLowerCase() + s.slice(1));
const whole = (v: number | null | undefined) => (v === null || v === undefined ? '–' : `${Math.round(v)}%`);
const num = (v: number) => v.toLocaleString('en-IN');
const count = (l: (Gap | null | undefined)[], w: Word) => l.filter((g) => g?.verdict === w).length;
const stopOf = (r: EntryRow) => `${r.exit.slice(3)}%`;
/** Exits by way in: `inside with 4% and 5% stops`. */
const where = (rows: EntryRow[]) => list((['inside', 'breakout'] as const).flatMap((t) => { const of = rows.filter((r) => r.trigger === t); return of.length ? [`${t === 'inside' ? 'bought at the next open' : 'bought on a breakout'} (${of.map((r) => lower(WAYS[r.exit].name)).join('; ')})`] : []; }));

/** The question: does waiting for the setup beat a random day of the same strong stocks. */
export function headline(p: EntryPlan): Finding {
  const main = p.rows.filter((r) => r.setup === 'main');
  const of = (w: Word) => main.filter((r) => r.againstRandom.verdict === w);
  if (!main.some((r) => r.trades) || of('few').length === main.length) return { text: 'Too few of your main setup in too few separate stretches of time to judge it: the tables only describe what happened.', values: [] };
  const [up, down] = [of('up'), of('down')];
  if (up.length && !down.length) return { text: 'Waiting for your setup, a compression near the 20-day average, clearly beat buying the same strong stocks on a random day of the same weeks with {0} of {1} exits: {2}. A good sign and not proof: this history has now been looked at three times.', values: [up.length, main.length, where(up)] };
  if (down.length && !up.length) return { text: 'Waiting for your setup, a compression near the 20-day average, clearly did worse than buying the same strong stocks on a random day of the same weeks with {0} of {1} exits, and better with none.', values: [down.length, main.length] };
  if (up.length) return { text: 'Your setup, a compression near the 20-day average, was clearly better than a random day of the same strong stocks with {0} of {1} exits and clearly worse with {2}: nothing to count on.', values: [up.length, main.length, down.length] };
  return { text: 'Waiting for your setup, a compression near the 20-day average, is not shown to beat buying the same strong stocks on a random day of the same weeks, whatever the exit: the difference could be luck.', values: [] };
}

export function answers(p: EntryPlan): { title: string; say: Finding }[] {
  const out: { title: string; say: Finding }[] = [];
  const main = p.setups.find((s) => s.id === 'main');
  const rows = p.rows.filter((r) => r.setup === 'main' && r.trades);
  if (!main || !rows.length) return out;
  const tight = (t: TriggerId) => rows.filter((r) => r.trigger === t && (TIGHT as readonly string[]).includes(r.exit));
  out.push({
    title: 'What was tested',
    say: { text: 'Every stock on NSE, not your trades and not a sample: {0} companies, {1} of them liquid enough at some time. The main setup came {2} times in {3} stocks: {4} trades at the next open, {5} on a breakout. With the four other setups, {6} signals and {7} trades.', values: [num(p.stocks), num(p.liquid), num(main.signals), num(main.stocks), num(main.inside), num(main.breakout), num(p.setups.reduce((a, s) => a + s.signals, 0)), num(p.setups.reduce((a, s) => a + s.inside + s.breakout, 0))] },
  });
  const each = (l: EntryRow[], f: (r: EntryRow) => string) => l.map((r) => `${f(r)} (${stopOf(r)})`).join(', ');
  const [inside, over] = [tight('inside'), tight('breakout')];
  out.push({
    title: 'The setup against a random day',
    say: { text: 'Your plan made, a trade on average after costs, against the same plan from a random day: at the next open {0}; on a breakout {1}. A breakout has two figures: with the low of its day after the buy, and before it. Daily bars cannot say which, so it is called better or worse only where both are.', values: [each(inside, (r) => `${signedPct(r.all.ret)} against ${signedPct(r.random.ret)}`) || '–', each(over, (r) => `${signedPct(r.all.ret)} or ${signedPct(r.kindRet)} against ${signedPct(r.random.ret)}`) || '–'] },
  });
  const nifty = rows.map((r) => r.nifty);
  out.push({ title: 'Against NIFTY 50', say: { text: 'For each year in the market the main setup was clearly ahead of NIFTY 50 with {0} of {1} exits and ways in, and clearly behind with {2}; the rest could be luck.', values: [count(nifty, 'up'), rows.length, count(nifty, 'down')] } });
  const early = [...inside, ...over];
  const fewer = count(early.map((r) => r.sooner), 'down');
  const more = count(early.map((r) => r.sooner), 'up');
  out.push({
    title: 'Early stop-outs',
    say: {
      text: 'Stopped within five sessions, the setup against a random day: at the next open {0}; on a breakout {1}. Clearly fewer in {2} of {3} cases, clearly more in {4}. Of those stopped, over +40% within a year after: {5}.',
      values: [each(inside, (r) => `${whole(r.soon)} against ${whole(r.randomSoon)}`) || '–', each(over, (r) => `${whole(r.soon)} or ${whole(r.kindSoon)} against ${whole(r.randomSoon)}`) || '–', fewer, early.length, more, each(inside, (r) => `${whole(r.missed)} against ${whole(r.randomMissed)}`) || '–'],
    },
  });
  const low = rows.filter((r) => r.exit === 'low');
  if (low.length)
    out.push({
      title: 'The setup’s low as the stop',
      say: { text: 'It was {0} under the price paid at the next open and {1} on a breakout, the middle one; {2} trades where it was over 10% away are left out. A trade made {3} with it.', values: [...main.distance.map((d) => (d === null ? '–' : `${d.toFixed(1)}%`)), num(main.tooWide[0] + main.tooWide[1]), low.map((r) => `${signedPct(r.all.ret)} (${lower(TRIGGERS[r.trigger].name)})`).join(' and ')] },
    });
  const others = p.rows.filter((r) => r.setup !== 'main');
  const clear = (w: Word) => (Object.keys(SETUPS) as SetupId[]).filter((s) => s !== 'main').flatMap((s) => { const n = others.filter((r) => r.setup === s && r.againstRandom.verdict === w).length; return n ? [`${lower(SETUPS[s].name)} (${n} of 14)`] : []; });
  const [good, bad] = [clear('up'), clear('down')];
  out.push({ title: 'The four other setups', say: { text: `Against a random day, clearly better: {0}; clearly worse: {1}. They were tried beside the main one and count in the same ${p.tests} tests.`, values: [list(good) || 'none', list(bad) || 'none'] } });
  const index = p.indices.find((i) => i.id === 'nifty50')?.later;
  const accounts = p.accounts.filter((a) => a.risk === 1 && (a.exit === 'day5' || a.exit === 'low' || a.exit === 'trail'));
  if (index && accounts.length)
    out.push({
      title: 'As an account, in the later part',
      say: { text: 'The main setup, the middle one of {0} orders of its signals, a year from {1}: {2}. NIFTY 50 made {3}.', values: [p.orders, dayWords(p.split), accounts.map((a) => `${signedPct(a.later.aYear[1])} with a worst fall of ${a.later.fall[1].toFixed(1)}% (${lower(TRIGGERS[a.trigger].name)}, ${lower(WAYS[a.exit].name)})`).join('; '), signedPct(index.aYear)] },
    });
  out.push({ title: 'How far to trust it', say: { text: 'This is the third test on the same years, after Swing plans and My exit plan, and the setups were chosen after seeing those. Whatever is clear here still has to prove itself on days to come{0}.', values: [p.looked ? `; the time from ${dayWords(p.split)} is no clean check` : ''] } });
  return out;
}

export const notes = (p: EntryPlan): string[] => [
  `${ENTRY} Liquid means ₹10 crore traded a day over 20 days. A stock was so on ${num(p.shapeDays)} days, all stocks together.`,
  'A setup counts from its first close, once in 20 sessions a stock; every one is taken, on every stock, none by chance.',
  ...(Object.keys(SETUPS) as SetupId[]).map((s) => `${SETUPS[s].name}: ${lower(SETUPS[s].about)}.`),
  'The setup’s high and low: a tight range’s ten days; a flag’s pole high and its own low; a flat base’s weeks; a VCP’s 45-day high and its last 15 days’ low; near the 20-day, the last ten sessions’. Of several at once, the narrowest.',
  `Inside: ${lower(TRIGGERS.inside.about)}. Breakout: ${lower(TRIGGERS.breakout.about)}.`,
  'Of a breakout’s day only this is known from daily bars: that the high was passed, the open, and the close. Whether the day’s low came before or after the buy is not. It is counted as after, so a stop inside that low is a loss that day, and beside it stands the average had it come before. A breakout is called clearly better only if it is so with the first, and clearly worse only if it is so with the second. An account counts the first. NIFTY is taken from that day’s open.',
  `A random day: up to ten stocks a session drawn by chance from those same strong, liquid stocks, in the setup or not, bought at the next open and sold the same way (${num(p.randomDays)} in all). Each trade is set against those of its own week; one with the setup’s low as its stop, against those with a stop of 2, 3, 4, 5, 6, 8 or 10%, whichever is nearest. A breakout is set against them too, though it is bought at another moment.`,
  'The exits are your plan with each stop, as in the test before this one; added are the setup’s low as a stop, and the 20% trailing stop with a 15% first stop.',
  `Trades across a price that tore apart overnight, over 40% down or two thirds up from the close before, are left out of every row: ${num(p.leftOut)}. NSE’s price bands do not allow such a move, and no split, bonus or demerger held here explains it. The days are listed for you to check.`,
  `Every company listed on NSE and those that have left it since ${p.from}: ${num(p.stocks)} in all, ${num(p.gone)} of them gone, valued at their last close. Costs are delivery charges and slippage of 0.1% to 1% a side; limit orders pay no slippage. No dividends.`,
  `“Clearly” means: months drawn again and again in blocks, all ${p.tests} tests of this page counted together, and the same in both halves of the time. NIFTY 50 and the early stop-outs were judged for the main setup alone. With so many tests only large and steady differences pass.`,
  `An account starts with ₹${num(p.capital)}, holds ten at most and a fifth of itself in one, and takes a day’s signals in a random order when there are more than places: ${p.orders} orders were tried.`,
];
