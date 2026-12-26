/**
 * Edge Lab → Buying in parts: the shapes of its answer (crates/edgelab
 * plans/parts.rs works it out) and what it says in plain words, shared by the
 * page and its file. The plan was named before any result and is told first,
 * against one buy; no row is picked for how it did. Pure.
 */
import { dayWords, ENTRY, type Gap, type IndexRow, type Lists, points, type Torn, type Word } from './studies';
import { type Finding, signedPct } from './trade-analytics';

// ---------------------------------------------------------------- shapes

export type PlanId = 'main' | 'one15' | 'one7' | 'stop6' | 'stop8' | 'four' | 'dip' | 'half' | 'tighter' | 'idle';
export interface PartSide {
  n: number;
  won: number;
  r: number;
  ret: number;
  aYear: number;
}
export interface PartRow {
  id: PlanId;
  stop: number;
  size: number;
  trades: number;
  all: PartSide;
  before: PartSide;
  after: PartSide;
  random: PartSide;
  gain: number | null;
  loss: number | null;
  median: number;
  worst: number;
  parts: number[];
  filled: number;
  reached: [number, number, number];
  ended: [number, number, number];
  /** Of 100 trades: the stock closed 50% over the first price while held; and it made that on the money put in. */
  halfUp: [number, number];
  firstPart: number;
  added: number;
  turned: number | null;
  losing: [number, number];
  back: number | null;
  risk: number;
  firstRisk: number;
  days: number;
  cost: number;
  stopped: number;
  open: number;
  byR: Gap | null;
  byMoney: Gap | null;
  nifty: Gap | null;
  againstRandom: Gap | null;
}
export interface Rally {
  id: 'setup' | 'random';
  trades: number;
  leftOut: number;
  share: number[];
  known: number[];
}
export interface PartAccount {
  id: PlanId;
  risk: number;
  size: number;
  whole: Lists;
  later: Lists;
  positions: number;
  passed: number;
  /** Of 100 signals: a place for them, and no money. */
  short: number;
  /** Of the money planned, how much was bought, percent. */
  firstBought: number;
  laterBought: number | null;
}
export interface PartsResult {
  from: string;
  to: string;
  split: string;
  looked: boolean;
  sessions: number;
  stocks: number;
  gone: number;
  liquid: number;
  signals: number;
  bought: number;
  randomDays: number;
  leftOut: number;
  torn: Torn[];
  capital: number;
  orders: number;
  tests: number;
  rows: PartRow[];
  byR7: Gap;
  byMoney7: Gap;
  rallies: Rally[];
  /** Every plan bought whole or not at all, the later parts' money set aside for them; the equal ones too. */
  accounts: PartAccount[];
  /** And nothing set aside. */
  loose: PartAccount[];
  equal: { by: 'fall' | 'invested'; level: number; accounts: PartAccount[] }[];
  indices: IndexRow[];
}

// ---------------------------------------------------------------- names

export const PLANS: Record<PlanId, { name: string; about: string }> = {
  main: { name: 'In parts, 7% on the whole', about: 'Buys 40% at the open, 30% after a close 5% above the first price and 30% after a close 10% above it. The stop is 15% for the first part alone, then 7% below the average price of all parts. After that it trails 20% below the highest close.' },
  one15: { name: 'One buy, 15% stop', about: 'Buys everything at the open. Sells after a close 15% below the price paid or 20% below the highest close since. Tracking follows this plan.' },
  one7: { name: 'One buy, 7% stop', about: 'Buys everything at the open. Sells after a close 7% below the price paid or 20% below the highest close since.' },
  stop6: { name: 'In parts, 6% on the whole', about: 'The main plan, with a 6% stop on the full position' },
  stop8: { name: 'In parts, 8% on the whole', about: 'The main plan, with an 8% stop on the full position' },
  four: { name: 'Four parts', about: 'Buys a quarter at the open, then a quarter after closes 4%, 8% and 12% above the first price' },
  dip: { name: 'Second part on a dip', about: 'Buys the second part on a pullback: a close within half an average day’s range of the 20-day average. The stock must first have moved a full day’s range above that average since the first buy, and must not be 7% below the first price. The third part is as in the main plan.' },
  half: { name: 'Half sold at +50%', about: 'The main plan, but half is sold by a limit order 50% above the average price. The rest trails.' },
  tighter: { name: '15% trailing once doubled', about: 'The main plan, but the trailing stop tightens to 15% once the position has been up 100%' },
  idle: { name: 'Sold if idle at 60 days', about: 'The main plan, but sold on the 60th trading day if it is not up 5% by then' },
};
export const COMPARED: readonly PlanId[] = ['main', 'one15', 'one7'];

export const rowOf = (p: PartsResult, id: PlanId): PartRow | undefined => p.rows.find((r) => r.id === id);

// ---------------------------------------------------------------- words

const list = (l: readonly string[]) => (l.length < 2 ? (l[0] ?? '') : `${l.slice(0, -1).join(', ')} and ${l.at(-1)}`);
const lower = (s: string) => s.charAt(0).toLowerCase() + s.slice(1);
const num = (v: number) => Math.round(v).toLocaleString('en-IN');
const whole = (v: number | null | undefined) => (v === null || v === undefined ? '–' : `${Math.round(v)}%`);
const of100 = (v: number | undefined) => (v === undefined ? '–' : String(Math.round(v)));
export const inR = (v: number | null | undefined): string => (v === null || v === undefined ? '–' : `${Math.abs(v) < 0.005 ? '' : v < 0 ? '−' : '+'}${Math.abs(v).toFixed(2)}R`);
/** How the three are told apart in a list of figures. */
const NTH: Partial<Record<PlanId, string>> = { main: 'in parts', one15: 'with one buy and 15%', one7: 'with one buy and 7%' };
const pct1 = (v: number) => `${v.toFixed(1)}%`;

/** The question he asked: do parts with a 7% stop on the whole beat one buy with a 15% stop. */
export function headline(p: PartsResult): Finding {
  const [main, one] = [rowOf(p, 'main'), rowOf(p, 'one15')];
  if (!main?.trades || !one || !main.byR || !main.byMoney || main.byR.verdict === 'few') return { text: 'Too few trades in too few separate stretches of time to judge it: the tables only describe what happened.', values: [] };
  const [r, money] = [main.byR.verdict, main.byMoney.verdict];
  const values = [inR(main.all.r), inR(one.all.r), pct1(main.size), pct1(one.size)];
  if (r === 'up' && money === 'up') return { text: 'Yes, in these years: buying in parts with a 7% stop on the whole made {0} a trade against {1} for one buy with a 15% stop, and clearly more for each rupee in the market as well. A good sign and not proof: this is the fourth look at the same years.', values };
  if (r === 'up') return { text: `Only as a larger bet: buying in parts with a 7% stop on the whole made {0} a trade against {1} for one buy with a 15% stop, clearly more, but with up to {2} of the account in a stock against {3}. ${money === 'down' ? 'For each rupee in the market it clearly made less.' : 'For each rupee in the market it is not shown to be better: that difference could be luck.'}`, values };
  if (r === 'down') return { text: 'No: buying in parts with a 7% stop on the whole made {0} a trade against {1} for one buy with a 15% stop, clearly less for the same planned risk.', values };
  return { text: 'Not shown: buying in parts with a 7% stop on the whole made {0} a trade against {1} for one buy with a 15% stop, for the same planned risk, and the difference could be luck.', values };
}

/** And the other: is a 50% rally what such a stock normally does. */
export function rallyWords(p: PartsResult): Finding {
  const [s, r] = [p.rallies.find((x) => x.id === 'setup'), p.rallies.find((x) => x.id === 'random')];
  if (!s || !s.known[0]) return { text: 'How often a stock rose 50% first cannot be told: no buy is 24 months old yet.', values: [] };
  return {
    text: `${s.share[0]! >= 50 ? 'A 50% rise before the stop is what most of these stocks did' : 'A 50% rise before a 7% stop is not the normal case'}: {0} of 100 closed 50% over the price paid before they closed 7% under it, {1} before 8%, {2} before 15%. At some time within 24 months {3} of 100 did. From a random day of such strong stocks: {4}, {5}, {6} and {7}.`,
    values: [...s.share.map(of100), ...(r?.share.map(of100) ?? ['–', '–', '–', '–'])],
  };
}

export function answers(p: PartsResult): { title: string; say: Finding }[] {
  const out: { title: string; say: Finding }[] = [{ title: 'Is a 50% rally normal', say: rallyWords(p) }];
  const [main, one, seven] = COMPARED.map((id) => rowOf(p, id));
  if (!main?.trades || !one || !seven) return out;
  out.push({
    title: 'What was tested',
    say: { text: 'Every signal of your main setup on every NSE stock, not your trades: {0} trades in {1} stocks, each bought in all ten ways. 1R is what the whole position is planned to risk, 1% of the account, in every row. A trade that only got the first part risks about {2}R.', values: [num(main.trades), num(p.bought), main.firstRisk.toFixed(2)] },
  });
  const line = (r: PartRow) => `${inR(r.all.r)} a trade, ${signedPct(r.all.ret)} on the money put in, ${points(r.all.aYear)} points a year over NIFTY for each rupee in the market`;
  out.push({ title: 'The three side by side', say: { text: 'In parts: {0}. One buy with 15%: {1}. One buy with 7%: {2}.', values: [line(main), line(one), line(seven)] } });
  const beside = (g: Gap | null) => (g?.verdict === 'up' ? 'clearly ahead of' : g?.verdict === 'down' ? 'clearly behind' : 'not clearly ahead of or behind');
  const than = (w: Word) => (w === 'up' ? 'clearly more' : w === 'down' ? 'clearly less' : w === 'few' ? 'too few to judge' : 'no clear difference');
  out.push({ title: 'Parts, or the tight stop alone', say: { text: 'Against one buy with the same 7% stop the parts made {0} in R and {1} for each rupee: this tells what the parts themselves do, apart from the tighter stop.', values: [than(p.byR7.verdict), than(p.byMoney7.verdict)] } });
  out.push({
    title: 'How much was bought',
    say: { text: 'The first part alone in {0} of 100 trades, two parts in {1}, all three in {2}; {3} of the full position on average. So the full size is there only when the stock has already risen.', values: [of100(main.parts[0]), of100(main.parts[1]), of100(main.parts[2]), whole(main.filled)] },
  });
  out.push({
    title: '5R and more',
    say: { text: 'Worth 3R, 5R and 10R at some close: {0}, {1} and {2} of 100 trades in parts; {3}, {4} and {5} with one buy and 15%. Ended with it: {6}, {7} and {8}; {9}, {10} and {11}. But 5R is a gain of 35% on a full position with a 7% stop and of 75% with a 15% one, so these do not compare the rises.', values: [...main.reached, ...one.reached, ...main.ended, ...one.ended].map(of100) },
  });
  out.push({
    title: '50% and more',
    say: { text: 'The same yardstick for both: the stock closed 50% over the first price while it was held in {0} of 100 trades in parts and {1} with one buy and 15%. Of 100 trades {2} and {3} made 50% or more on the money put in: later parts are bought higher, so they make less on their money.', values: [...[0, 1].flatMap((i) => [main.halfUp[i], one.halfUp[i]])].map(of100) },
  });
  out.push({
    title: 'What adding did',
    say: { text: 'The first part made {0} a trade by itself and the later parts added {1}. Of the trades that were added to, {2} of 100 were then stopped at a loss: up 5% and more, bought more, and all of it was gone.', values: [inR(main.firstPart), inR(main.added), of100(main.turned ?? undefined)] },
  });
  out.push({
    title: 'What it feels like',
    say: { text: 'In fifty trades one after the other the longest run of losses was {0} in the middle fifty and {1} in the worst; with one buy and 15% {2} and {3}. Trades that had been worth 3R gave back {4} of their best, the middle one; with one buy {5}.', values: [main.losing[0], main.losing[1], one.losing[0], one.losing[1], whole(main.back), whole(one.back)] },
  });
  const others = p.rows.filter((r) => !COMPARED.includes(r.id));
  const named = (f: (r: PartRow) => Gap | null, w: Word) => list(others.filter((r) => f(r)?.verdict === w).map((r) => lower(PLANS[r.id].name))) || 'none';
  out.push({ title: 'The variations', say: { text: 'Against one buy with 15%, clearly more R: {0}; clearly less: {1}. For each rupee in the market clearly better: {2}; clearly worse: {3}. They were tried beside the plan and count in the same tests; the best of them is not a finding.', values: [named((r) => r.byR, 'up'), named((r) => r.byR, 'down'), named((r) => r.byMoney, 'up'), named((r) => r.byMoney, 'down')] } });
  out.push({ title: 'The setup and NIFTY 50', say: { text: 'For each rupee in the market the plan was {0} NIFTY 50, and {1} the same plan begun on a random day of the same strong stocks.', values: [beside(main.nifty), beside(main.againstRandom)] } });
  const acc = COMPARED.flatMap((id) => p.accounts.filter((a) => a.id === id));
  if (acc.length === 3) {
    const say = (l: PartAccount[]) => l.map((a) => `${lower(PLANS[a.id].name)} ${signedPct(a.whole.aYear[1])} a year with a worst fall of ${pct1(a.whole.fall[1])}`).join('; ');
    const each = (f: (a: PartAccount) => number | null) => list(acc.filter((a) => f(a) !== null).map((a) => `${whole(f(a))} ${NTH[a.id]}`));
    out.push({ title: 'As accounts, 1% planned at risk', say: { text: 'A plan is begun only if all of it fits, and the money of its later parts is set aside until they are bought or can come no more. The middle of {0} orders over all years: {1}. {2} of the money was invested on average with the parts, {3} with one buy and 15%: more money at work makes more in good years and loses more in bad ones, and is no edge by itself.', values: [p.orders, say(acc), whole(acc[0]!.whole.invested), whole(acc[1]!.whole.invested)] } });
    out.push({ title: 'What the money allowed', say: { text: 'Bought of the money planned for first buys: {0}; for later parts: {1}. Signals passed over in all, for want of a place or of the cash: {2}; of all signals, had a place but not the cash: {3}.', values: [each((a) => a.firstBought), each((a) => a.laterBought), each((a) => a.passed), each((a) => a.short)] } });
    const free = p.loose.find((a) => a.id === 'main');
    if (free) out.push({ title: 'With no money set aside', say: { text: 'If each buy takes what cash there is, the plan is not followed as it is: {0} of the money planned for first parts was bought and {1} of that for later ones. It made {2} a year with a worst fall of {3}.', values: [whole(free.firstBought), whole(free.laterBought), signedPct(free.whole.aYear[1]), pct1(free.whole.fall[1])] } });
    const fall = p.equal.find((e) => e.by === 'fall');
    if (fall?.accounts.length === 3) out.push({ title: 'With the same worst fall', say: { text: 'Each made small enough to fall about {0} at worst in the middle order, over all years: {1}. In the later part alone their falls differ.', values: [pct1(fall.level), fall.accounts.map((a) => `${lower(PLANS[a.id].name)} ${signedPct(a.whole.aYear[1])} a year at ${a.risk.toFixed(2)}% risk`).join('; ')] } });
  }
  out.push({ title: 'How far to trust it', say: { text: 'This is the fourth test on the same years. The plan was fixed before it was run, but by somebody who had read the three before. Whatever is clear here still has to prove itself on days to come{0}.', values: [p.looked ? `; the time from ${dayWords(p.split)} is no clean check` : ''] } });
  return out;
}

export const notes = (p: PartsResult): string[] => [
  'This is the fourth look at the same years, after Swing plans, My exit plan and My entry and exit.',
  `${ENTRY} Liquid means ₹10 crore traded a day over 20 days.`,
  'The signal is the main setup of My entry and exit, a compression near the 20-day average: its first close, once in 20 sessions a stock, bought at the next open.',
  'The position when full is 1% of the account over the stop on the whole: 14.3% with 7%, 16.7% with 6%, 12.5% with 8%, 6.7% for one buy with 15%; a fifth at the most. No stage risks more than 1R at the stop’s own price, and the first part alone about 0.86R; an open under the stop loses more.',
  'Stops are decided on the close and sold at the next open. The stop on the whole is under the average price of all that is held; it never moves down. The trailing stop counts from the highest close since the first buy, and the higher of the two holds.',
  'A part is asked for by a close within 60 sessions of the first buy and bought at the next open. Not if the stop, as it would be with that part in, were more than 15% under the part’s price, or the trailing stop were the higher one by then. That is worked out with the close that asks, and again with the open; a part turned down may come after a later close. Two parts asked for by one close are both bought.',
  'Costs are charged on each part: delivery charges and slippage of 0.1% to 1% a side; a limit order pays no slippage. No dividends. Nothing is held for more than 504 sessions.',
  `A random day: up to ten stocks a session drawn by chance from the same strong, liquid stocks, bought in the same ways (${num(p.randomDays)} in all). Each trade is set against those of its own week.`,
  'In R tells what a trade made for what it risked. For each rupee in the market tells what the money made over NIFTY 50 while it was there, a year. A plan that is only better in the first is a larger bet.',
  `The 50% rally is counted on closes, for buys whose 24 months are over. Those with a price that tore apart in that time, or in the year before it, are left out: ${num(p.rallies[0]?.leftOut ?? 0)} of the setup’s and ${num(p.rallies[1]?.leftOut ?? 0)} random days. The random days count by the week of the setup’s buys.`,
  'Losses in a row are looked for in groups of fifty trades by date; the last group is the last fifty, so it shares some with the one before.',
  `Trades across a price that tore apart overnight are left out of every row: ${num(p.leftOut)}. The days are listed.`,
  `Every company listed on NSE and those that have left it since ${p.from}: ${num(p.stocks)} in all, ${num(p.gone)} of them gone, valued at their last close.`,
  `“Clearly” means: months drawn again and again in blocks, all ${p.tests} tests of this page counted together, and the same in both halves of the time.`,
  `An account starts with ₹${num(p.capital)}, holds ten at most, and takes a day’s signals in a random order: ${p.orders} orders. A position is bought whole or skipped, and the money of its later parts is set aside until they are bought, can come no more (after 60 sessions, half sold, or the price too far gone) or the trade ends. “Money not set aside” is without that: buys, later parts first and in a random order, take what cash there is. For equal falls, or equal money invested, the risk of the plan and the two single buys was lowered, never raised, until all three had the least of the three over all years; the later part is not levelled by itself.`,
];
