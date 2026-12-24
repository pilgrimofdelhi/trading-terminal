/**
 * How the owner's own trading went, out of the tradebook (lib/tradebook-store):
 * Holdings → Analytics. Pure, tested without a page; the charts behind the
 * entries, the splits and the charges are the server's (`/api/tradebook/context`,
 * bins/server tradebook/context.rs), read by lib/trade-context.
 *
 * **A trade** is a position from nothing held back to nothing held in one stock:
 * buying more and selling in parts are one trade, not one a lot.
 *
 * - A stock's day is netted first, as the Realised view and the taxman do: what was
 *   both bought and sold that day is an intraday trade of its own, at the day's
 *   average prices, even beside a holding; the rest adds to or takes from the holding.
 * - What was sold of a position still open is a trade so far (`partial`): the shares sold, first in,
 *   first out, against what they cost, up to the latest sale. Once the rest is sold it is one full
 *   trade in its place, never both. The shares still held are listed apart, in no figure.
 * - Shares sold that the tradebook never saw bought have no cost: left out, and counted.
 * - A split or bonus while held multiplies the shares and divides their cost. Where the price
 *   fell for a reason that is not a loss, or may not be (a demerger, a large rights issue, a
 *   fall nothing explains), the trade is held out to be checked rather than told as a loss.
 * - Cash parked in liquid, gilt and bond funds is no trade: left out, and counted.
 */
import { companyOf, type Isins } from './trade-marks';
import { daysBetween, MOVED, niftyOf, stockKeys, type After, type Context, type Entry, type NoSetup, type SetupId } from './trade-context';
import { fyOf, type Trade } from './tradebook';

// ---------------------------------------------------------------- trades

/** Why a trade is held out of the figures: the price fell with a rights issue or demerger, by itself, or no prices are here to tell. */
export type Doubt = 'action' | 'jump' | 'unknown';

export interface Round {
  id: string;
  key: string;
  symbol: string;
  kind: 'delivery' | 'intraday';
  /** The first buy's day and the last sale's, `YYYY-MM-DD`. */
  entry: string;
  exit: string;
  /** The last sale's time where the file has one: the order trades ended in. */
  ended: string;
  /** All that was paid for the shares (of a part sold, for those), and got for them. */
  cost: number;
  got: number;
  /** The shares sold, as they are counted at the last sale (of a part sold, today). */
  qty: number;
  charges: number;
  /** After the charges, where they are known; `pct` of the cost. */
  net: number;
  pct: number;
  /** Calendar days held; 0 for an intraday trade. */
  days: number;
  /** Shares and cost were adjusted for a split or bonus. */
  split: boolean;
  doubt: Doubt | null;
  /** Part sold: the figures are of the shares sold, `of` those bought, in today's shares. */
  partial?: { sold: number; of: number };
  /** The day of the latest buy: a later one than `entry` was added to it. */
  added: string;
  /** What NIFTY 50 made on the same money over the same days, in percent, each lot from its buy to its sale; null where a day has no NIFTY, and for an intraday trade. */
  nifty: number | null;
}

/** A day's delivery sale of one stock, of the shares whose cost is known. */
export interface Sold {
  id: string;
  key: string;
  symbol: string;
  date: string;
  price: number;
  cost: number;
  got: number;
  /** Its own, and those of the shares' buys. */
  charges: number;
  /** After them, where they are known; `pct` of the cost. */
  net: number;
  pct: number;
  /** Absent with no word from the server on what came after. */
  after?: After;
}

export interface OpenRound {
  key: string;
  symbol: string;
  entry: string;
  /** What is held now, at its own cost (first in, first out). */
  qty: number;
  cost: number;
  /** Made on the part already sold, before charges: a trade so far of its own. */
  booked: number;
  added: string;
  /** What NIFTY 50 would have made of their cost to the stock's latest close, in percent; null as for a trade. */
  nifty: number | null;
  /** The price moved by more or less than the stock did, as for a trade: what it is worth says too little. */
  doubt: Doubt | null;
  parked: boolean;
  /** The buys still held, the first first, in today's shares. */
  lots: { date: string; qty: number; price: number }[];
}

export interface Unknown {
  symbol: string;
  date: string;
  qty: number;
}

export interface Rounds {
  /** Trades over, and the part sold of those that are not. */
  closed: Round[];
  open: OpenRound[];
  /** Each day's delivery sale of a stock, none doubted or parked, in the order made. */
  sales: Sold[];
  /** Sales, or parts of them, of shares never bought in the tradebook. */
  unknown: Unknown[];
  /** Closed trades held out to be checked, and those in cash-like funds. */
  doubted: Round[];
  parked: Round[];
  /** Whether every trade's charges are estimated: else none are taken off. */
  charged: boolean;
}

/** Funds money waits in; a company of such a name (its ISIN says so) is none. */
const isParked = (key: string, symbol: string): boolean => !/^IN[E9]/.test(key) && /LIQUID|CASH|GILT|GSEC|BOND|^\d+GS\d+/.test(symbol);

/** No smaller than a share is a holding once a split or bonus has left a part of one, paid out in cash. */
const isFlat = (qty: number, split: boolean) => qty <= (split ? 0.999 : 1e-6);
/** With no prices to look for a split in, a loss this deep may be one. */
const DEEP = -0.45;

interface Held {
  entry: string;
  lots: { date: string; qty: number; price: number }[];
  added: string;
  cost: number;
  /** Charges of all bought, and of what was sold. */
  buyCharges: number;
  sellCharges: number;
  split: boolean;
  doubt: Doubt | null;
  /** What was sold so far: shares, their cost and price, and as things stood at the latest sale. */
  sold: { qty: number; cost: number; got: number; /** Its cost as NIFTY would have left it, NaN where unknown. */ market: number; exit: string; ended: string; split: boolean; doubt: Doubt | null };
}

export function roundsOf(trades: readonly Trade[], context: Context | null): Rounds {
  const keys = stockKeys(trades);
  interface Day { date: string; bq: number; bv: number; sq: number; sv: number; ended: string }
  const stocks = new Map<string, { symbol: string; named: string; days: Map<string, Day> }>();
  trades.forEach((t, i) => {
    const s = stocks.get(keys[i]!) ?? { symbol: t.symbol, named: '', days: new Map<string, Day>() };
    stocks.set(keys[i]!, s);
    // By its latest name.
    if (t.time >= s.named) [s.symbol, s.named] = [t.symbol, t.time];
    const d = s.days.get(t.date) ?? { date: t.date, bq: 0, bv: 0, sq: 0, sv: 0, ended: t.date };
    s.days.set(t.date, d);
    if (t.buy) {
      d.bq += t.qty;
      d.bv += t.qty * t.price;
    } else {
      d.sq += t.qty;
      d.sv += t.qty * t.price;
      if (t.time > d.ended) d.ended = t.time;
    }
  });

  const nifty = niftyOf(context);
  /** What NIFTY made of a rupee from one day to another; NaN where either has none. */
  const market = (from: string, to: string) => (nifty(to) ?? Number.NaN) / (nifty(from) ?? Number.NaN);
  const percent = (now: number, cost: number) => (cost > 0 && Number.isFinite(now) ? (now / cost - 1) * 100 : null);
  const all: Round[] = [];
  const sales: Sold[] = [];
  const open: OpenRound[] = [];
  const unknown: Unknown[] = [];
  let charged = context !== null;
  for (const [key, { symbol, days }] of stocks) {
    const here = context?.stocks[key];
    const events = here?.events ?? [];
    let next = 0;
    let held: Held | null = null;
    const qty = () => (held ? held.lots.reduce((a, l) => a + l.qty, 0) : 0);
    /** What took effect by `date`'s open, on the shares held from before it. */
    const adjust = (date: string) => {
      for (; next < events.length && events[next]![0] <= date; next += 1) {
        const [, factor, kind] = events[next]!;
        if (!held || !(factor > 0)) continue;
        if (kind === 'split' || kind === 'bonus') {
          held.lots = held.lots.map((l) => ({ ...l, qty: l.qty / factor, price: l.price * factor }));
          held.sold.qty /= factor;
          held.split = true;
        } else if (kind === 'jump') held.doubt = 'jump';
        else if (Math.abs(1 - factor) > MOVED) held.doubt ??= 'action';
      }
    };
    /** With no prices here to look for a split in, whether a loss may be one. */
    const deep = (cost: number, got: number): Doubt | null => (!here?.market && got / cost - 1 <= DEEP ? 'unknown' : null);
    const add = (r: Omit<Round, 'id' | 'key' | 'symbol' | 'net' | 'pct' | 'days'>) =>
      all.push({ ...r, id: `${key}|${r.entry}|${r.exit}|${r.kind}`, key, symbol, net: 0, pct: 0, days: daysBetween(r.entry, r.exit) });
    for (const d of [...days.values()].sort((a, b) => (a.date < b.date ? -1 : 1))) {
      const paid = here?.days[d.date]?.charges;
      if (!paid) charged = false;
      const [cBoth, cBuy, cSell] = paid ?? [0, 0, 0];
      adjust(d.date);
      const both = Math.min(d.bq, d.sq);
      const [buyAt, sellAt] = [d.bq > 0 ? d.bv / d.bq : 0, d.sq > 0 ? d.sv / d.sq : 0];
      if (both > 0) add({ kind: 'intraday', entry: d.date, exit: d.date, ended: d.ended, cost: both * buyAt, got: both * sellAt, qty: both, charges: cBoth, split: false, doubt: null, added: d.date, nifty: null });
      const buying = d.bq - both;
      if (buying > 1e-9) {
        held ??= { entry: d.date, lots: [], added: d.date, cost: 0, buyCharges: 0, sellCharges: 0, split: false, doubt: null, sold: { qty: 0, cost: 0, got: 0, market: 0, exit: '', ended: '', split: false, doubt: null } };
        held.added = d.date;
        held.lots.push({ date: d.date, qty: buying, price: buyAt });
        held.cost += buying * buyAt;
        held.buyCharges += cBuy;
      }
      const selling = d.sq - both;
      if (selling <= 1e-9) continue;
      let left = selling;
      if (held) {
        const before = { ...held.sold };
        for (let lot = held.lots[0]; lot && left > 1e-9; lot = held.lots[0]) {
          const take = Math.min(left, lot.qty);
          held.sold.qty += take;
          held.sold.cost += take * lot.price;
          held.sold.got += take * sellAt;
          held.sold.market += take * lot.price * market(lot.date, d.date);
          lot.qty -= take;
          left -= take;
          if (lot.qty <= 1e-9) held.lots.shift();
        }
        held.sellCharges += cSell * ((selling - left) / selling);
        const [costNow, gotNow] = [held.sold.cost - before.cost, held.sold.got - before.got];
        const after = here?.days[d.date]?.after;
        if (!held.doubt && !deep(costNow, gotNow) && !isParked(key, symbol))
          sales.push({ id: `${key}|${d.date}`, key, symbol, date: d.date, price: sellAt, got: gotNow, cost: costNow, charges: cSell * ((selling - left) / selling) + (held.cost > 0 ? held.buyCharges * (costNow / held.cost) : 0), net: 0, pct: 0, ...(after ? { after } : {}) });
        // What comes after, a demerger say, is no doubt on what was sold before it.
        Object.assign(held.sold, { exit: d.date, ended: d.ended, split: held.split, doubt: held.doubt });
        if (isFlat(qty(), held.split)) {
          const { entry, added, cost, buyCharges, sellCharges, sold } = held;
          add({ kind: 'delivery', entry, exit: sold.exit, ended: sold.ended, cost, got: sold.got, qty: sold.qty, charges: buyCharges + sellCharges, split: sold.split, doubt: sold.doubt ?? deep(cost, sold.got), added, nifty: percent(sold.market, sold.cost) });
          held = null;
        }
      }
      if (left > 1e-6) unknown.push({ symbol, date: d.date, qty: left });
    }
    adjust('9999-12-31');
    if (!held) continue;
    const { entry, lots, added, cost, buyCharges, sellCharges, sold, doubt } = held as Held;
    const left = qty();
    const costLeft = lots.reduce((a, l) => a + l.qty * l.price, 0);
    const last = here?.last?.[0] ?? '';
    open.push({ key, symbol, entry, qty: left, cost: costLeft, booked: sold.got - sold.cost, added, nifty: percent(lots.reduce((a, l) => a + l.qty * l.price * (!last ? Number.NaN : l.date < last ? market(l.date, last) : 1), 0), costLeft), doubt, parked: isParked(key, symbol), lots });
    if (sold.exit)
      add({ kind: 'delivery', entry, exit: sold.exit, ended: sold.ended, cost: sold.cost, got: sold.got, qty: sold.qty, charges: sellCharges + (cost > 0 ? buyCharges * (sold.cost / cost) : 0), split: sold.split, doubt: sold.doubt ?? deep(sold.cost, sold.got), partial: { sold: sold.qty, of: sold.qty + left }, added, nifty: percent(sold.market, sold.cost) });
  }
  for (const r of [...all, ...sales]) {
    if (!charged) r.charges = 0;
    r.net = r.got - r.cost - r.charges;
    // Bought for nothing (shares credited at no price): no percentage of it.
    r.pct = r.cost > 0 ? (r.net / r.cost) * 100 : 0;
  }
  all.sort((a, b) => (a.ended < b.ended ? -1 : a.ended > b.ended ? 1 : a.id < b.id ? -1 : 1));
  const parked = all.filter((r) => isParked(r.key, r.symbol));
  const rest = all.filter((r) => !isParked(r.key, r.symbol));
  return {
    closed: rest.filter((r) => !r.doubt),
    open: open.sort((a, b) => (a.entry < b.entry ? 1 : -1)),
    sales: sales.sort((a, b) => (a.date < b.date ? -1 : a.date > b.date ? 1 : a.id < b.id ? -1 : 1)),
    unknown,
    doubted: rest.filter((r) => r.doubt),
    parked,
    charged,
  };
}

// ---------------------------------------------------------------- filters

export type Kind = 'delivery' | 'intraday' | 'both';
/** `all`, the last 3 or 12 months, or a financial year `FY2025-26`; by the day a trade ended. */
export type Period = string;

/** `YYYY-MM-DD` so many months before `today`; the month's last day where it has no such day. */
export function monthsBefore(today: string, months: number): string {
  const [y, m, d] = today.split('-').map(Number) as [number, number, number];
  const last = new Date(Date.UTC(y, m - months, 0)).getUTCDate();
  return new Date(Date.UTC(y, m - 1 - months, Math.min(d, last))).toISOString().slice(0, 10);
}

export function inPeriod(exit: string, period: Period, today: string): boolean {
  if (period === '3m' || period === '12m') return exit > monthsBefore(today, period === '3m' ? 3 : 12);
  return period.startsWith('FY') ? fyOf(exit) === period : true;
}

export const pick = (list: readonly Round[], kind: Kind, period: Period, today: string): Round[] => list.filter((r) => (kind === 'both' || r.kind === kind) && inPeriod(r.exit, period, today));

// ---------------------------------------------------------------- figures

export interface Figures {
  trades: number;
  wins: number;
  losses: number;
  /** Of them, how many are the part sold of a position still open. */
  partial: number;
  /** Ended to the paisa where they began: in the count, neither won nor lost. */
  even: number;
  winRate: number | null;
  avgWinPct: number | null;
  avgLossPct: number | null;
  /** The average gain over the average loss, both in percent; Infinity with no loss. */
  payoff: number | null;
  /** All won over all lost, ₹; Infinity with no loss. */
  profitFactor: number | null;
  avgRs: number | null;
  avgPct: number | null;
  net: number;
  charges: number;
  winDays: number | null;
  lossDays: number | null;
  best: Round | null;
  worst: Round | null;
  /** The deepest fall of the running total from its highest, 0 or more. */
  drawdown: number;
  /** Losses in a row, at the most: a trade that broke even neither adds nor ends it. */
  losing: number;
}

const won = (r: Round) => r.net >= 0.005;
const lost = (r: Round) => r.net <= -0.005;
export const sum = (xs: readonly number[]) => xs.reduce((a, x) => a + x, 0);
export const mean = (xs: readonly number[]): number | null => (xs.length ? sum(xs) / xs.length : null);
const over = (a: number | null, b: number | null): number | null => (a === null ? null : b ? a / Math.abs(b) : Number.POSITIVE_INFINITY);

/** Trades in the order they ended. */
export function figuresOf(list: readonly Round[]): Figures {
  const [w, l] = [list.filter(won), list.filter(lost)];
  let [total, top, drawdown, run, losing] = [0, 0, 0, 0, 0];
  for (const r of list) {
    total += r.net;
    top = Math.max(top, total);
    drawdown = Math.max(drawdown, top - total);
    run = lost(r) ? run + 1 : won(r) ? 0 : run;
    losing = Math.max(losing, run);
  }
  const by = (better: (a: Round, b: Round) => boolean, from: Round[]) => from.reduce<Round | null>((a, r) => (!a || better(r, a) ? r : a), null);
  const [avgWinPct, avgLossPct] = [mean(w.map((r) => r.pct)), mean(l.map((r) => r.pct))];
  return {
    trades: list.length,
    wins: w.length,
    losses: l.length,
    partial: list.filter((r) => r.partial).length,
    even: list.length - w.length - l.length,
    winRate: list.length ? (w.length / list.length) * 100 : null,
    avgWinPct,
    avgLossPct,
    payoff: over(avgWinPct, avgLossPct),
    profitFactor: w.length ? over(sum(w.map((r) => r.net)), sum(l.map((r) => r.net))) : l.length ? 0 : null,
    avgRs: mean(list.map((r) => r.net)),
    avgPct: mean(list.map((r) => r.pct)),
    net: total,
    charges: sum(list.map((r) => r.charges)),
    winDays: mean(w.map((r) => r.days)),
    lossDays: mean(l.map((r) => r.days)),
    best: by((a, b) => a.net > b.net, w),
    worst: by((a, b) => a.net < b.net, l),
    drawdown,
    losing,
  };
}

/** The running total after each trade. */
export function runningOf(list: readonly Round[]): number[] {
  let at = 0;
  return list.map((r) => (at += r.net));
}

/** Every month from the first trade's end to the last's, those with none at 0. */
export function monthsOf(list: readonly Round[]): { month: string; net: number; trades: number }[] {
  const by = new Map<string, { net: number; trades: number }>();
  for (const r of list) {
    const m = by.get(r.exit.slice(0, 7)) ?? { net: 0, trades: 0 };
    by.set(r.exit.slice(0, 7), { net: m.net + r.net, trades: m.trades + 1 });
  }
  const all = [...by.keys()].sort();
  const out: { month: string; net: number; trades: number }[] = [];
  if (!all.length) return out;
  for (let [y, m] = all[0]!.split('-').map(Number) as [number, number]; ; m === 12 ? ((y += 1), (m = 1)) : (m += 1)) {
    const month = `${y}-${String(m).padStart(2, '0')}`;
    out.push({ month, ...(by.get(month) ?? { net: 0, trades: 0 }) });
    if (month >= all.at(-1)!) return out;
  }
}

const EDGES = [-20, -15, -10, -5, 0, 5, 10, 15, 20, 30, 50];

/** How many trades ended in each span of percent, from `from` up to `to`, none left out. */
export function spreadOf(list: readonly Round[]): { from: number; to: number; trades: number }[] {
  const at = [Number.NEGATIVE_INFINITY, ...EDGES, Number.POSITIVE_INFINITY];
  return at.slice(1).map((to, i) => ({ from: at[i]!, to, trades: list.filter((r) => r.pct >= at[i]! && r.pct < to).length }));
}

// ---------------------------------------------------------------- groups

/** Fewer trades than this say too little about a group. */
export const ENOUGH = 10;

export interface SetupRule {
  id: SetupId;
  name: string;
  rule: string;
}

/** The setups in the order the server tries them (context.rs `setup_of`): the first that fits is the trade's. */
export const SETUP_RULES: readonly SetupRule[] = [
  { id: 'below200', name: 'Below the 200-day average', rule: 'Bought under the 200-day average price.' },
  { id: 'extended', name: 'Extended', rule: 'Bought 20% or more above the 50-day average price.' },
  { id: 'breakout', name: 'Breakout', rule: 'Bought above the highest price of the 50 days before.' },
  { id: 'pullback20', name: 'Pullback to the 10 or 20-day average', rule: 'Bought 5% or more below the 20-day high, within 3% of the 10 or 20-day average, the 50-day average rising.' },
  { id: 'pullback50', name: 'Pullback to the 50-day average', rule: 'The same fall, but nearest the 50-day average and within 3% of it.' },
  { id: 'other', name: 'Other', rule: 'None of the above.' },
];

export const NO_SETUP: Record<NoSetup, string> = {
  short: 'under 50 days of prices before the buy',
  none: 'no prices here around that day',
  scale: 'the price paid does not match the chart',
};

export type By = 'setup' | 'rs' | 'regime' | 'volume' | 'pivot' | 'sector' | 'size' | 'hold' | 'weekday';

export interface Split {
  id: By;
  name: string;
  /** What it is, and when it could be known. */
  about: string;
  /** Known before the buy, so a fair way to compare entries. */
  before: boolean;
}

export const SPLITS: readonly Split[] = [
  { id: 'setup', name: 'Setup', about: 'Your tradebook does not say why you bought, so each setup is worked out here from the daily prices before the day you first bought, and the price you paid. A trade gets the first rule that fits, from the top.', before: true },
  { id: 'rs', name: 'Against NIFTY', about: 'The stock’s gain over the three months to the day before you bought, less NIFTY 50’s, in percentage points.', before: true },
  { id: 'regime', name: 'Market', about: 'The Market Regime panel’s reading of the whole market on the day before you bought.', before: true },
  { id: 'volume', name: 'Entry day volume', about: 'Entry day: the whole day’s volume against its 50-day average. You could not have known it in full when you bought.', before: false },
  { id: 'pivot', name: 'Pocket pivot', about: 'Entry day: whether it closed up, above the 50-day average, on more volume than any down day of the 10 before. Known only after the close.', before: false },
  { id: 'sector', name: 'Sector', about: 'The stock’s sector as listed today.', before: true },
  { id: 'size', name: 'Position size', about: 'All you paid for the shares, your trades here cut into three equal parts by it.', before: true },
  { id: 'hold', name: 'Time held', about: 'Calendar days from the first buy to the last sale, or the latest of a part sold. Known only once it is sold: cut losses are short by nature, so this does not say how long to hold.', before: false },
  { id: 'weekday', name: 'Weekday', about: 'The weekday you first bought.', before: true },
];

export interface GroupRow {
  key: string;
  name: string;
  rule?: string;
  figures: Figures;
  /** Too few trades to judge. */
  few: boolean;
}

export interface Grouped {
  rows: GroupRow[];
  /** Trades that could not be placed, by why. */
  without: { why: string; trades: number }[];
}

export const entryOf = (r: Round, context: Context | null): Entry | null => context?.stocks[r.key]?.days[r.entry]?.entry ?? null;

const WEEKDAYS = ['Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday'];
const NO_PRICES = 'no prices here for the stock';

type Placed = { at: number; key: string; name: string; rule?: string } | { why: string };
type Rupees = (v: number) => string;

/** How a list is split: where each of its trades goes, `at` the row's place. */
function placer(by: By, list: readonly Round[], context: Context | null, rupees: Rupees): (r: Round) => Placed {
  const steps = (v: number | undefined, edges: readonly number[], names: readonly string[], why: string): Placed => {
    if (v === undefined) return { why };
    const at = edges.filter((e) => v >= e).length;
    return { at, key: String(at), name: names[at]! };
  };
  const entry = (r: Round) => entryOf(r, context);
  switch (by) {
    case 'setup':
      return (r) => {
        const e = entry(r);
        if (!e) return { why: NO_PRICES };
        const at = SETUP_RULES.findIndex((s) => s.id === e.setup);
        return at < 0 ? { why: NO_SETUP[e.setup as NoSetup] ?? NO_PRICES } : { at, key: e.setup, name: SETUP_RULES[at]!.name, rule: SETUP_RULES[at]!.rule };
      };
    case 'rs':
      return (r) => steps(entry(r)?.rs, [0, 20], ['Behind NIFTY', 'Ahead by up to 20 points', 'Ahead by 20 points or more'], 'under three months of prices before the buy');
    case 'regime':
      return (r) => steps(entry(r)?.regime, [1, 2], ['Downtrend', 'Choppy', 'Uptrend'], 'no reading of the market for that day');
    case 'volume':
      return (r) => steps(entry(r)?.dayVolume, [1, 2], ['Below average', '1 to 2 times the average', '2 times the average or more'], 'no volume here for that day');
    case 'pivot':
      return (r) => {
        const p = entry(r)?.dayPivot;
        return p === undefined ? { why: 'no volume here for that day' } : { at: p ? 0 : 1, key: String(p), name: p ? 'A pocket pivot day' : 'Any other day' };
      };
    case 'sector':
      return (r) => {
        const s = context?.stocks[r.key]?.sector;
        return s ? { at: 0, key: s, name: s } : { why: 'no sector known for the stock' };
      };
    case 'size': {
      const costs = list.map((r) => r.cost).sort((a, b) => a - b);
      const [a, b] = [costs[Math.floor(costs.length / 3)] ?? 0, costs[Math.floor((costs.length * 2) / 3)] ?? 0];
      return (r) => steps(r.cost, [a, b], [`Smallest (under ${rupees(a)})`, `Middle (${rupees(a)} to ${rupees(b)})`, `Largest (${rupees(b)} or more)`], '');
    }
    case 'hold':
      return (r) => steps(r.days, [1, 6, 21, 61], ['The same day', '1 to 5 days', '6 to 20 days', '21 to 60 days', 'Over 60 days'], '');
    case 'weekday':
      return (r) => {
        const d = new Date(`${r.entry}T00:00:00Z`).getUTCDay();
        return { at: d, key: String(d), name: WEEKDAYS[d]! };
      };
  }
}

/**
 * The list split one way. Never in the order of how groups did: a setup keeps its rule's place, a band its size's, and
 * sectors go by how many trades they have.
 */
export function groupBy(by: By, list: readonly Round[], context: Context | null, rupees: Rupees = String): Grouped {
  const place = placer(by, list, context, rupees);
  const rows = new Map<string, { at: number; name: string; rule?: string; list: Round[] }>();
  const without = new Map<string, number>();
  for (const r of list) {
    const p = place(r);
    if ('why' in p) {
      without.set(p.why, (without.get(p.why) ?? 0) + 1);
      continue;
    }
    const row = rows.get(p.key) ?? { at: p.at, name: p.name, ...(p.rule ? { rule: p.rule } : {}), list: [] };
    rows.set(p.key, row);
    row.list.push(r);
  }
  return {
    rows: [...rows]
      .map(([key, { at, list: l, ...g }]) => ({ at, key, ...g, figures: figuresOf(l), few: l.length < ENOUGH }))
      .sort((a, b) => a.at - b.at || b.figures.trades - a.figures.trades || (a.name < b.name ? -1 : 1))
      .map(({ at: _, ...g }) => g),
    without: [...without].map(([why, trades]) => ({ why, trades })).sort((a, b) => b.trades - a.trades),
  };
}

/** Whether a way to split is worth showing: weekdays only once each of the five has enough trades. */
export function isWorth(by: By, list: readonly Round[], kind: Kind): boolean {
  if (by === 'hold') return kind !== 'intraday';
  if (by !== 'weekday') return true;
  const days = [0, 0, 0, 0, 0, 0, 0];
  for (const r of list) days[new Date(`${r.entry}T00:00:00Z`).getUTCDay()]! += 1;
  return days.slice(1, 6).every((n) => n >= 2 * ENOUGH);
}

// ---------------------------------------------------------------- what the count allows

/** The win rates (0 to 1) a record of `wins` in `n` is in keeping with: Wilson's interval. */
export function wilson(wins: number, n: number, z = 1.96): [number, number] {
  if (!n) return [0, 1];
  const [p, zz] = [wins / n, (z * z) / n];
  const mid = p + zz / 2;
  const half = z * Math.sqrt((p * (1 - p) + zz / 4) / n);
  return [Math.max(0, (mid - half) / (1 + zz)), Math.min(1, (mid + half) / (1 + zz))];
}

/** The gaps between two win rates their records are in keeping with (Newcombe's, from the two above). */
export function gapOf(w1: number, n1: number, w2: number, n2: number, z: number): [number, number] {
  const [p1, p2] = [w1 / n1, w2 / n2];
  const [[l1, u1], [l2, u2]] = [wilson(w1, n1, z), wilson(w2, n2, z)];
  return [p1 - p2 - Math.hypot(p1 - l1, u2 - p2), p1 - p2 + Math.hypot(u1 - p1, p2 - l2)];
}

/** The averages these figures are in keeping with, 95 times in 100: drawn again and again from themselves, always the same way. */
export const likelyMean = (xs: readonly number[], rounds = 2000): [number, number] => likelyMeanBy(xs.map((x) => [x]), rounds);

/** The same where figures come in groups that share their luck, those of one day: whole groups are drawn. */
export function likelyMeanBy(groups: readonly (readonly number[])[], rounds = 2000): [number, number] {
  let seed = 0x9e3779b9;
  // mulberry32
  const random = () => {
    seed = (seed + 0x6d2b79f5) | 0;
    let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4_294_967_296;
  };
  const totals = groups.map(sum);
  const means = Float64Array.from({ length: rounds }, () => {
    let [a, n] = [0, 0];
    for (let i = 0; i < groups.length; i += 1) {
      const at = Math.floor(random() * groups.length);
      a += totals[at]!;
      n += groups[at]!.length;
    }
    return a / n;
  }).sort();
  return [means[Math.floor(rounds * 0.025)]!, means[Math.ceil(rounds * 0.975) - 1]!];
}

/** A line of What stands out: a sentence with its values, for lib/i18n `tlf`. */
export interface Finding {
  text: string;
  values: (string | number)[];
}

/** Fewer closed trades than this, and nothing is said to stand out. */
const LEAST = 20;
/** Two groups differ only past what chance does once in 370 looks: some 25 groups are looked at each time. */
const Z_GROUPS = 3;

/** `+1.2%`, `−0.4%`, `0.0%`; a dash for nothing. */
export function signedPct(v: number | null, digits = 1): string {
  if (v === null || !Number.isFinite(v)) return '–';
  const size = Math.abs(v).toFixed(digits);
  return `${Number(size) === 0 ? '' : v > 0 ? '+' : '−'}${size}%`;
}

/**
 * At most four facts, each only where the trades are enough for it: how the average trade stands to nothing, how much a few
 * trades made and a few lost, the one or two groups that won clearly more or less often than the rest, how long winners and
 * losers were held.
 */
export function findingsOf(list: readonly Round[], context: Context | null, kind: Kind, rupees: Rupees = String): Finding[] {
  if (list.length < LEAST) return [];
  const f = figuresOf(list);
  const out: Finding[] = [];
  const [lo, hi] = likelyMean(list.map((r) => r.pct));
  const avg = signedPct(f.avgPct);
  if (lo > 0) out.push({ text: 'Your average trade made {0}. Over {1} trades, that is more than luck alone would usually give.', values: [avg, f.trades] });
  else if (hi < 0) out.push({ text: 'Your average trade came to {0}. Over {1} trades, that is a worse result than bad luck alone would usually give.', values: [avg, f.trades] });
  else out.push({ text: 'Your average trade came to {0}. With {1} trades of such different results, that is not clearly above or below zero.', values: [avg, f.trades] });

  const gaps: { strength: number; finding: Finding }[] = [];
  for (const s of SPLITS) {
    if (!s.before || !isWorth(s.id, list, kind)) continue;
    const { rows } = groupBy(s.id, list, context, rupees);
    const [n, wins] = [sum(rows.map((g) => g.figures.trades)), sum(rows.map((g) => g.figures.wins))];
    for (const g of rows) {
      const [n1, w1] = [g.figures.trades, g.figures.wins];
      const [n2, w2] = [n - n1, wins - w1];
      if (g.few || n2 < ENOUGH) continue;
      const [a, b] = gapOf(w1, n1, w2, n2, Z_GROUPS);
      if (a <= 0 && b >= 0) continue;
      const text = a > 0 ? '{0} — {1}: {2}% of {3} trades won, against {4}% of the other {5}. A gap this wide is rarely chance.' : '{0} — {1}: only {2}% of {3} trades won, against {4}% of the other {5}. A gap this wide is rarely chance.';
      gaps.push({ strength: a > 0 ? a : -b, finding: { text, values: [s.name, g.name, Math.round((w1 / n1) * 100), n1, Math.round((w2 / n2) * 100), n2] } });
    }
  }
  gaps.sort((a, b) => b.strength - a.strength);
  // Of two groups, one's gap is the other's told again: one line a way to split.
  const told = gaps.map((g) => g.finding).filter((g, i, all) => all.findIndex((x) => x.values[0] === g.values[0]) === i).slice(0, 2);

  const [w, l] = [list.filter(won), list.filter(lost)];
  // Plain counts: a few trades that are half or more of all that was won, or lost.
  if (list.length >= 3 * ENOUGH && w.length >= ENOUGH) {
    const gains = w.map((r) => r.net).sort((x, y) => y - x);
    const share = sum(gains.slice(0, 5)) / sum(gains);
    if (share >= 0.5) out.push({ text: 'Your 5 best trades made {0}% of everything your {1} winners made.', values: [Math.round(share * 100), w.length] });
  }
  if (list.length >= 3 * ENOUGH && l.length >= ENOUGH) {
    const worst = [...l].sort((x, y) => x.net - y.net).slice(0, 3);
    const share = sum(worst.map((r) => r.net)) / sum(l.map((r) => r.net));
    if (share >= 0.5) out.push({ text: 'Your 3 largest losses are {0}% of everything your {1} losers lost, held {2} days on average.', values: [Math.round(share * 100), l.length, Math.round(mean(worst.map((r) => r.days))!)] });
  }
  out.push(...told.slice(0, 1));
  if (kind !== 'intraday' && w.length >= ENOUGH && l.length >= ENOUGH) {
    const [a, b] = [likelyMean(w.map((r) => r.days)), likelyMean(l.map((r) => r.days))];
    if (a[0] > b[1] || b[0] > a[1]) out.push({ text: 'You held winners for {0} days on average and losers for {1}.', values: [Math.round(f.winDays!), Math.round(f.lossDays!)] });
  }
  out.push(...told.slice(1));
  return out.slice(0, 4);
}

// ---------------------------------------------------------------- charts here

/** The market of a trade's stock, to open its chart: the server's word, else the list of ISINs', else none. */
export function marketFinder(isins: Isins, context: Context | null): (r: { key: string; symbol: string }) => string | null {
  const byKey = new Map<string, string>();
  for (const [market, isin] of isins.of) {
    const key = isin.startsWith('INE') ? isin.slice(0, 9) : isin;
    // NSE's chart where a company has both.
    if (!byKey.has(key) || market.endsWith('_NS')) byKey.set(key, market);
  }
  return ({ key, symbol }) => context?.stocks[key]?.market ?? byKey.get(key) ?? [`index:${companyOf(symbol)}_NS`, `index:${companyOf(symbol)}_BO`].find((m) => isins.of.has(m)) ?? null;
}
