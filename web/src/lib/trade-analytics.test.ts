/** Trades grouped and figured by hand. Invented trades only. Run with `deno task test`. */
import { ENOUGH, figuresOf, findingsOf, gapOf, groupBy, inPeriod, isWorth, likelyMean, marketFinder, monthsBefore, monthsOf, pick, roundsOf, runningOf, SETUP_RULES, SPLITS, spreadOf, wilson, type Round } from './trade-analytics.ts';
import { readContext, stockKeys, type Context, type Entry } from './trade-context.ts';
import { analyse, type Trade } from './tradebook.ts';
import { Isins } from './trade-marks.ts';

declare const Deno: { test(name: string, fn: () => void): void };

function eq(got: unknown, want: unknown, what = 'value') {
  if (JSON.stringify(got) !== JSON.stringify(want)) throw new Error(`${what}: got ${JSON.stringify(got)}, want ${JSON.stringify(want)}`);
}
function near(got: number | null | undefined, want: number, what = 'value', by = 1e-6) {
  if (typeof got !== 'number' || Math.abs(got - want) > by) throw new Error(`${what}: got ${got}, want ${want}`);
}

let id = 0;
const ISIN = 'INE111A01017';
/** `B 100 @ 50` on a day. */
const t = (date: string, side: 'B' | 'S', qty: number, price: number, more: Partial<Trade> = {}): Trade => ({ symbol: 'AAA', isin: ISIN, date, time: `${date}T10:00:00`, exchange: 'NSE', buy: side === 'B', qty, price, id: String((id += 1)), ...more });
const KEY = 'INE111A01';
const closedOf = (trades: Trade[], c: Context | null = null) => roundsOf(trades, c).closed;
/** Trades made straight from their results, a day apart. */
const made = (nets: number[], more: (i: number) => Partial<Round> = () => ({})): Round[] =>
  nets.map((net, i) => {
    const day = new Date(Date.UTC(2026, 0, 5 + i)).toISOString().slice(0, 10);
    return { id: String(i), key: `K${i}`, symbol: `S${i}`, kind: 'delivery', entry: day, exit: day, ended: day, cost: 1000, got: 1000 + net, qty: 10, charges: 0, net, pct: net / 10, days: 5, split: false, doubt: null, added: day, nifty: null, ...more(i) };
  });

Deno.test('bought more and sold in parts is one trade, from flat to flat', () => {
  // Paid 100×50 + 50×60 = 8,000; got 60×70 + 90×55 = 9,150.
  const list = [t('2026-01-05', 'B', 100, 50), t('2026-01-12', 'B', 50, 60), t('2026-01-20', 'S', 60, 70), t('2026-02-04', 'S', 90, 55)];
  const [r, ...more] = closedOf(list);
  eq(more.length, 0);
  eq([r!.entry, r!.exit, r!.days, r!.cost, r!.got, r!.net], ['2026-01-05', '2026-02-04', 30, 8000, 9150, 1150]);
  near(r!.pct, 14.375);
  // The same ₹ as the lots matched first in, first out.
  near(analyse(list).closed.reduce((a, c) => a + c.gain, 0), 1150);
  // Flat, then bought again: another trade.
  eq(closedOf([...list, t('2026-03-02', 'B', 10, 60), t('2026-03-03', 'S', 10, 61)]).map((x) => x.net), [1150, 10]);
});

Deno.test('what was sold of a position still open is a trade so far, the shares left none', () => {
  // 100 at 10 and 100 at 12; 150 sold at 15: booked 100×5 + 50×3; 50 left at 12.
  const r = roundsOf([t('2026-01-05', 'B', 100, 10), t('2026-01-06', 'B', 100, 12), t('2026-02-02', 'S', 150, 15)], null);
  eq(r.closed.map((x) => [x.cost, x.got, x.net, x.entry, x.exit, x.days, x.partial]), [[1600, 2250, 650, '2026-01-05', '2026-02-02', 28, { sold: 150, of: 200 }]]);
  eq([r.unknown.length, figuresOf(r.closed).partial], [0, 1]);
  eq(r.open, [{ key: KEY, symbol: 'AAA', entry: '2026-01-05', qty: 50, cost: 600, booked: 650, added: '2026-01-06', nifty: null, doubt: null, parked: false, lots: [{ date: '2026-01-06', qty: 50, price: 12 }] }]);
});

Deno.test('80% sold, then the rest: a part, then one full trade in its place', () => {
  // 100 at 50; 80 at 75: +2,000 on 4,000. The last 20 at 40: +1,800 on 5,000.
  const most = [t('2026-01-05', 'B', 100, 50), t('2026-02-02', 'S', 80, 75)];
  const [part, ...none] = closedOf(most);
  eq([none.length, part!.net, part!.pct, part!.partial], [0, 2000, 50, { sold: 80, of: 100 }]);
  const [full, ...more] = closedOf([...most, t('2026-03-02', 'S', 20, 40)]);
  eq([more.length, full!.net, full!.pct, full!.exit, full!.partial ?? null], [0, 1800, 36, '2026-03-02', null]);
  // Two part sales are one trade so far, ended by the latest: 40×25 and 40×(−5).
  const two = closedOf([t('2026-01-05', 'B', 100, 50), t('2026-02-02', 'S', 40, 75), t('2026-02-09', 'S', 40, 45)]);
  eq(two.map((x) => [x.net, x.exit, x.partial!.sold]), [[800, '2026-02-09', 80]]);
  // And one at a loss is a loss: 50 of 100 at 40.
  const f = figuresOf(closedOf([t('2026-01-05', 'B', 100, 50), t('2026-02-02', 'S', 50, 40)]));
  eq([f.losses, f.net, f.avgLossPct], [1, -500, -20]);
});

Deno.test('a part sold carries its share of the charges', () => {
  // 100 at 50, ₹30 to buy; 80 sold, ₹20 to sell: 20 + 30 × 80%.
  const days = { '2026-01-05': { charges: [0, 30, 0] as [number, number, number] }, '2026-02-02': { charges: [0, 0, 20] as [number, number, number] } };
  const [r] = closedOf([t('2026-01-05', 'B', 100, 50), t('2026-02-02', 'S', 80, 75)], ctx([], days));
  eq([r!.charges, r!.net], [44, 1956]);
});

Deno.test('a part sold on either side of a split, or before a demerger', () => {
  // 10 at 1,000, 4 sold at 1,100; 1 for 5; 20 of the 30 left sold at 210. Cost 4,000 + 4,000, got 4,400 + 4,200.
  const r = roundsOf([t('2026-01-05', 'B', 10, 1000), t('2026-01-12', 'S', 4, 1100), t('2026-03-02', 'S', 20, 210)], ctx([['2026-02-10', 0.2, 'split']]));
  eq(r.closed.map((x) => [x.cost, x.got, x.net, x.split, x.partial]), [[8000, 8600, 600, true, { sold: 40, of: 50 }]]);
  eq(r.open.map((o) => [o.qty, o.cost, o.booked]), [[10, 2000, 600]]);
  // A 1:1 bonus, then half sold: 10 of the 20 at 60 against half of 1,000. Its economic result: +100.
  const b = roundsOf([t('2026-01-05', 'B', 10, 100), t('2026-03-02', 'S', 10, 60)], ctx([['2026-02-10', 0.5, 'bonus']]));
  eq([b.closed.map((x) => [x.cost, x.net]), b.open[0]!.cost], [[[500, 100]], 500]);
  // What was sold before a demerger is in no doubt; what was sold after it is.
  const parted = (exit: string) => {
    const x = roundsOf([t('2026-01-05', 'B', 10, 1000), t(exit, 'S', 8, 900)], ctx([['2026-02-10', 0.6, 'other']]));
    return [x.closed.length, x.doubted.map((d) => [d.doubt, !!d.partial])];
  };
  eq(parted('2026-02-02'), [1, []]);
  eq(parted('2026-03-02'), [0, [['action', true]]]);
  // With no prices here, a part sold at half its cost may be a split too; and a part of money parked is parked.
  eq(roundsOf([t('2026-01-05', 'B', 10, 1000), t('2026-02-02', 'S', 8, 500)], null).doubted.map((d) => d.doubt), ['unknown']);
  const liquid = { symbol: 'LIQUIDBEES', isin: 'INF732E01037' };
  const p = roundsOf([t('2026-01-05', 'B', 10, 1000, liquid), t('2026-02-02', 'S', 8, 1000, liquid)], null);
  eq([p.closed.length, p.parked.length], [0, 1]);
});

Deno.test('shares sold but never bought here are left out and counted', () => {
  // 10 bought, 25 sold: a trade of 10, and 15 with no cost.
  const r = roundsOf([t('2026-01-05', 'B', 10, 100), t('2026-01-08', 'S', 25, 110)], null);
  eq(r.closed.map((x) => [x.cost, x.got, x.net]), [[1000, 1100, 100]]);
  eq(r.unknown, [{ symbol: 'AAA', date: '2026-01-08', qty: 15 }]);
  eq([r.closed.length, r.unknown.length], [1, 1]);
  const none = roundsOf([t('2026-01-08', 'S', 25, 110)], null);
  eq([none.closed.length, none.unknown.length, none.open.length], [0, 1, 0]);
});

Deno.test('a day’s buys and sales beside a held position are a trade of their own', () => {
  // 100 held at 50. On the 12th, 40 bought at 60 and 40 sold at 62: intraday +80. The 100 then sold at 55: +500.
  const r = closedOf([t('2026-01-05', 'B', 100, 50), t('2026-01-12', 'S', 40, 62), t('2026-01-12', 'B', 40, 60), t('2026-01-19', 'S', 100, 55)]);
  eq(r.map((x) => [x.kind, x.net, x.days]), [['intraday', 80, 0], ['delivery', 500, 14]]);
  // More bought than sold that day: the rest joins the holding, at the day's average price of 60.
  const more = roundsOf([t('2026-01-05', 'B', 100, 50), t('2026-01-12', 'B', 60, 60), t('2026-01-12', 'S', 40, 62), t('2026-01-19', 'S', 120, 55)], null);
  eq(more.closed.map((x) => [x.kind, x.cost, x.net]), [['intraday', 2400, 80], ['delivery', 6200, 400]]);
});

/** A context with one stock. */
const ctx = (events: Context['stocks'][string]['events'], days: Context['stocks'][string]['days'] = {}, market: string | undefined = 'index:AAA_NS'): Context => ({ left: 0, stocks: { [KEY]: { ...(market ? { market } : {}), events, days } } });

Deno.test('a split while held multiplies the shares, and its new ISIN is the same stock', () => {
  // 10 at 1,000, split 1 for 5, 50 at 210 under the new ISIN: +500, not a loss of 7,900.
  const list = [t('2026-01-05', 'B', 10, 1000), t('2026-03-02', 'S', 50, 210, { isin: 'INE111A01025' })];
  const r = roundsOf(list, ctx([['2026-02-10', 0.2, 'split']]));
  eq([r.closed.map((x) => [x.net, x.split]), r.unknown.length, r.open.length], [[[500, true]], 0, 0]);
  // Before the buy, or on its very day, it is no matter.
  eq(closedOf([t('2026-02-10', 'B', 50, 200), t('2026-03-02', 'S', 50, 210)], ctx([['2026-02-10', 0.2, 'split']])).map((x) => [x.net, x.split]), [[500, false]]);
  // On the day it is sold it took effect that morning.
  eq(closedOf([t('2026-01-05', 'B', 10, 1000), t('2026-02-10', 'S', 50, 210)], ctx([['2026-02-10', 0.2, 'split']])).map((x) => x.net), [500]);
  // A 1:2 bonus on 5 shares is 7 and cash for a half: 7 sold is flat.
  const half = roundsOf([t('2026-01-05', 'B', 5, 300), t('2026-03-02', 'S', 7, 220)], ctx([['2026-02-10', 2 / 3, 'split']]));
  eq([half.closed.map((x) => x.net), half.open.length], [[40], 0]);
  // Still held: in today's shares.
  const open = roundsOf([t('2026-01-05', 'B', 10, 1000)], ctx([['2026-02-10', 0.2, 'split']])).open[0]!;
  eq([open.qty, open.cost], [50, 10000]);
});

Deno.test('a fall that may be no loss is held out, not told as one', () => {
  const list = [t('2026-01-05', 'B', 10, 1000), t('2026-03-02', 'S', 10, 600)];
  const doubt = (c: Context | null, l = list) => {
    const r = roundsOf(l, c);
    return [r.closed.length, r.doubted.map((x) => x.doubt)];
  };
  eq(doubt(ctx([['2026-02-10', 0.6, 'other']])), [0, ['action']], 'a demerger');
  eq(doubt(ctx([['2026-02-10', 0.97, 'other']])), [1, []], 'a small rights issue');
  eq(doubt(ctx([['2026-02-10', 0.4, 'jump']])), [0, ['jump']]);
  eq(doubt(ctx([])), [1, []], 'a loss of 40% with the prices here to say so is one');
  const deep = [t('2026-01-05', 'B', 10, 1000), t('2026-03-02', 'S', 10, 500)];
  eq(doubt(ctx([]), deep), [1, []], 'and one of 50%');
  eq(doubt(null, deep), [0, ['unknown']], 'but not with no prices to look in');
  eq(doubt({ left: 0, stocks: { [KEY]: { events: [], days: {} } } }, deep), [0, ['unknown']]);
});

Deno.test('cash in liquid funds is no trade, a company of such a name is one', () => {
  const buySell = (symbol: string, isin: string) => [t('2026-01-05', 'B', 10, 1000, { symbol, isin }), t('2026-01-09', 'S', 10, 1000, { symbol, isin })];
  const r = roundsOf([...buySell('LIQUIDBEES', 'INF732E01037'), ...buySell('BONDADA', 'INE0Q0U01015')], null);
  eq([r.parked.map((x) => x.symbol), r.closed.map((x) => x.symbol)], [['LIQUIDBEES'], ['BONDADA']]);
});

Deno.test('charges are taken off once every trade has them, by the part of a sale that is known', () => {
  const days = { '2026-01-05': { charges: [0, 6, 0] as [number, number, number] }, '2026-01-08': { charges: [0, 0, 25] as [number, number, number] } };
  const list = [t('2026-01-05', 'B', 10, 100), t('2026-01-08', 'S', 25, 110)];
  // +100, less 6 and 10 of 25 shares' worth of the sale's 25.
  const r = roundsOf(list, ctx([], days));
  eq([r.charged, r.closed[0]!.charges, r.closed[0]!.net], [true, 16, 84]);
  const some = roundsOf([...list, t('2026-01-09', 'B', 1, 5)], ctx([], days));
  eq([some.charged, some.closed[0]!.net], [false, 100], 'a day the server has not seen: none at all are taken off');
});

Deno.test('one stock by one name', () => {
  // As bins/server tradebook/context/tests.rs.
  const rows = [['AAA', 'INE111A01017'], ['AAA', 'INE111A01025'], ['NEWAAA', 'INE111A01025'], ['AAA', ''], ['AAA', 'INE222B01011'], ['BEES', 'INF732E01011'], ['BEES', 'INF204KB14I2'], ['BEES2', 'INF204KB14I2'], ['GOLDX', 'INF204KB17I5'], ['PLAIN', '']];
  eq(stockKeys(rows.map(([symbol, isin]) => ({ symbol: symbol!, isin: isin! }))), ['INE111A01', 'INE111A01', 'INE111A01', 'INE111A01', 'INE222B01', 'INF732E01011', 'INF732E01011', 'INF732E01011', 'INF204KB17I5', 'PLAIN']);
});

Deno.test('every figure by hand', () => {
  // +100, −50, −30, 0, −20, +200 on ₹1,000 each: 2 won, 3 lost, 1 even.
  const f = figuresOf(made([100, -50, -30, 0, -20, 200], (i) => ({ days: [10, 2, 3, 9, 4, 20][i]!, charges: 1 })));
  eq([f.trades, f.wins, f.losses, f.even], [6, 2, 3, 1]);
  near(f.winRate, 100 / 3);
  near(f.avgWinPct, 15);
  near(f.avgLossPct, -10 / 3);
  near(f.payoff, 4.5);
  near(f.profitFactor, 3);
  near(f.avgRs, 200 / 6);
  near(f.avgPct, 20 / 6);
  eq([f.net, f.charges, f.winDays, f.lossDays, f.best!.net, f.worst!.net], [200, 6, 15, 3, 200, -50]);
  // From 100 down to 0; the even trade neither adds to nor ends the three losses.
  eq([f.drawdown, f.losing], [100, 3]);
  eq(runningOf(made([100, -50, 25])), [100, 50, 75]);
  // A loss from the start is a fall from nothing.
  eq(figuresOf(made([-40, 10])).drawdown, 40);
});

Deno.test('no loser, no winner, and nothing at all', () => {
  const all = figuresOf(made([10, 20, 0]));
  eq([all.payoff === Number.POSITIVE_INFINITY, all.profitFactor === Number.POSITIVE_INFINITY, all.avgLossPct, all.worst, all.drawdown, all.losing], [true, true, null, null, 0, 0]);
  near(all.winRate, 200 / 3);
  const none = figuresOf(made([-10, -20]));
  eq([none.payoff, none.profitFactor, none.winRate, none.best], [null, 0, 0, null]);
  const empty = figuresOf([]);
  eq([empty.trades, empty.winRate, empty.payoff, empty.profitFactor, empty.avgRs, empty.net], [0, null, null, null, null, 0]);
  const even = figuresOf(made([0]));
  eq([even.even, even.winRate, even.profitFactor], [1, 0, null]);
});

Deno.test('months with none are kept, and the spread leaves no trade out', () => {
  const list = made([10, 20, -5], (i) => ({ exit: ['2025-11-28', '2025-11-30', '2026-02-02'][i]! }));
  eq(monthsOf(list), [{ month: '2025-11', net: 30, trades: 2 }, { month: '2025-12', net: 0, trades: 0 }, { month: '2026-01', net: 0, trades: 0 }, { month: '2026-02', net: -5, trades: 1 }]);
  eq(monthsOf([]), []);
  const s = spreadOf(made([-900, -200, -1, 0, 49, 50, 499, 500, 9000]));
  eq(s.reduce((a, b) => a + b.trades, 0), 9);
  eq(s.filter((b) => b.trades).map((b) => [b.from, b.trades]), [[null, 1], [-20, 1], [-5, 1], [0, 2], [5, 1], [30, 1], [50, 2]], 'spans');
});

Deno.test('periods go by the day a trade ended', () => {
  eq([monthsBefore('2026-05-31', 3), monthsBefore('2026-03-15', 12), monthsBefore('2026-01-10', 3)], ['2026-02-28', '2025-03-15', '2025-10-10']);
  const at = (d: string, p: string) => inPeriod(d, p, '2026-12-23');
  eq([at('2026-09-23', '3m'), at('2026-09-24', '3m'), at('2025-12-23', '12m'), at('2019-01-01', 'all')], [false, true, false, true]);
  eq([at('2026-03-31', 'FY2025-26'), at('2026-04-01', 'FY2025-26'), at('2026-04-01', 'FY2026-27')], [true, false, true]);
  const list = made([1, 2, 3], (i) => ({ kind: i === 1 ? 'intraday' : 'delivery' }));
  eq([pick(list, 'delivery', 'all', '2026-12-23').length, pick(list, 'intraday', 'all', '2026-12-23').length, pick(list, 'both', 'all', '2026-12-23').length], [2, 1, 3]);
});

/** A context giving trade `i` of `made` an entry. */
const entries = (n: number, of: (i: number) => Entry | undefined, sector: (i: number) => string | undefined = () => undefined): Context => ({
  left: 0,
  stocks: Object.fromEntries(
    made(Array(n).fill(0)).map((r, i) => {
      const [entry, s] = [of(i), sector(i)];
      return [r.key, { events: [], ...(s ? { sector: s } : {}), days: { [r.entry]: { charges: [0, 0, 0] as [number, number, number], ...(entry ? { entry } : {}) } } }];
    }),
  ),
});

Deno.test('groups keep their rules’ order however they did, and those that cannot be placed are counted', () => {
  const list = made([-1, 5, 5, -1, 5, 5]);
  const setups = ['other', 'breakout', 'short', 'below200', 'breakout'] as const;
  const g = groupBy('setup', list, entries(6, (i) => (setups[i] ? { setup: setups[i]! } : undefined)));
  eq(g.rows.map((r) => [r.key, r.figures.trades, r.figures.net, r.few]), [['below200', 1, -1, true], ['breakout', 2, 10, true], ['other', 1, -1, true]]);
  eq(g.without, [{ why: 'under 50 days of prices before the buy', trades: 1 }, { why: 'no prices here for the stock', trades: 1 }]);
  eq(groupBy('setup', list, null).without, [{ why: 'no prices here for the stock', trades: 6 }]);
  // Sectors by how many trades, not how they did.
  eq(groupBy('sector', list, entries(6, () => undefined, (i) => (i === 1 ? 'Best' : i < 5 ? 'Most' : undefined))).rows.map((r) => r.name), ['Most', 'Best']);
  const rs = groupBy('rs', list, entries(6, (i) => ({ setup: 'other', rs: [-0.1, 0, 19.9, 20, 50][i]! }))).rows.map((r) => [r.key, r.figures.trades]);
  eq(rs, [['0', 1], ['1', 2], ['2', 2]]);
  eq(groupBy('regime', list, entries(6, (i) => ({ setup: 'other', regime: (i % 3) as 0 | 1 | 2 }))).rows.map((r) => r.name), ['Downtrend', 'Choppy', 'Uptrend']);
  eq(groupBy('hold', made([1, 1, 1, 1, 1], (i) => ({ days: [0, 5, 6, 60, 61][i]! })), null).rows.map((r) => r.name), ['The same day', '1 to 5 days', '6 to 20 days', '21 to 60 days', 'Over 60 days']);
  eq(groupBy('size', made([1, 1, 1, 1, 1, 1], (i) => ({ cost: (i + 1) * 100 })), null).rows.map((r) => [r.name, r.figures.trades]), [['Smallest (under 300)', 2], ['Middle (300 to 500)', 2], ['Largest (500 or more)', 2]]);
  // 10 is enough, 9 is not.
  eq([groupBy('hold', made(Array(9).fill(1)), null).rows[0]!.few, groupBy('hold', made(Array(10).fill(1)), null).rows[0]!.few, ENOUGH], [true, false, 10]);
  eq([isWorth('weekday', made(Array(60).fill(1)), 'delivery'), isWorth('weekday', made(Array(140).fill(1)), 'delivery'), isWorth('hold', [], 'intraday')], [false, true, false]);
  eq(SPLITS.filter((s) => /Entry day/.test(s.about) || s.id === 'pivot').every((s) => !s.before), true);
  eq(SETUP_RULES.at(-1)!.id, 'other');
});

Deno.test('what a count allows', () => {
  // Wilson's 95% for 5 of 10, and the ends.
  const [a, b] = wilson(5, 10);
  near(a, 0.2366, 'low', 1e-3);
  near(b, 0.7634, 'high', 1e-3);
  eq([wilson(0, 10)[0], wilson(10, 10)[1], wilson(0, 0)], [0, 1, [0, 1]]);
  // Newcombe's own example: 56 of 70 against 48 of 80, 0.0524 to 0.3339.
  const g = gapOf(56, 70, 48, 80, 1.96);
  near(g[0], 0.0524, 'low', 1e-3);
  near(g[1], 0.3339, 'high', 1e-3);
  const m = likelyMean([1, 2, 3, 4, 5]);
  eq(m[0] > 1 && m[0] < 3 && m[1] > 3 && m[1] < 5, true);
  eq(likelyMean([1, 2, 3, 4, 5]), m, 'the same every time');
  eq(likelyMean([7, 7, 7]), [7, 7]);
});

Deno.test('what stands out is said only where the trades are enough', () => {
  eq(findingsOf(made(Array(19).fill(50)), null, 'delivery'), []);
  const said = (l: Round[], c: Context | null = null) => findingsOf(l, c, 'delivery').map((f) => f.text.replace(/\{(\d)\}/g, (_, i) => String(f.values[+i])));
  // Wins and losses that all but cancel.
  const even = made(Array.from({ length: 30 }, (_, i) => (i % 2 ? 100 : -96)));
  eq(said(even), ['Your average trade came to +0.2%. With 30 trades of such different results, that is not clearly above or below zero.']);
  // 40 breakouts, 30 won; 40 others, 8 won.
  const list = made(Array.from({ length: 80 }, (_, i) => ((i < 40 ? i < 30 : i < 48) ? 100 : -50)));
  const c = entries(80, (i) => ({ setup: i < 40 ? 'breakout' : 'other' }));
  const lines = said(list, c);
  eq(lines.filter((l) => l.startsWith('Setup')), ['Setup — Breakout: 75% of 40 trades won, against 20% of the other 40. A gap this wide is rarely chance.'], 'once, not again for the others');
  // The same rates on a quarter of the trades: not said.
  const few = Array.from({ length: 20 }, (_, i) => ((i < 10 ? i < 7 : i < 12) ? 100 : -50));
  eq(said(made(few), entries(20, (i) => ({ setup: i < 10 ? 'breakout' : 'other' }))).some((l) => l.startsWith('Setup')), false);
  // What only the entry day's close told is never offered as a finding.
  eq(said(list, entries(80, (i) => ({ setup: 'other', dayPivot: i < 40 }))).some((l) => /pivot/i.test(l)), false);
  // Winners held long, losers cut; five trades making most of it.
  const held = made(Array.from({ length: 40 }, (_, i) => (i < 5 ? 5000 : i % 2 ? 50 : -40)), (i) => ({ days: i < 5 || i % 2 ? 40 : 6 }));
  const h = said(held);
  eq(h.includes('You held winners for 40 days on average and losers for 6.'), true, h.join(' | '));
  eq(h.some((l) => /^Your 5 best trades made 97% of everything your 22 winners made/.test(l) || /^Your 5 best trades made 9\d%/.test(l)), true, h.join(' | '));
  eq(h.length <= 4, true);
  // 12 losers of 40, three of them ₹1,000 each held 700 days, the other nine ₹100: 3,000 of 3,900.
  const heavy = made(Array.from({ length: 40 }, (_, i) => (i < 3 ? -1000 : i < 12 ? -100 : 200)), (i) => ({ days: i < 3 ? 700 : 10 }));
  eq(said(heavy).includes('Your 3 largest losses are 77% of everything your 12 losers lost, held 700 days on average.'), true, said(heavy).join(' | '));
  eq(said(made(Array.from({ length: 40 }, (_, i) => (i < 12 ? -100 : 200)))).some((l) => /largest losses/.test(l)), false, 'spread alike: not said');
});

Deno.test('a trade’s chart, by the server or the list of ISINs', () => {
  const isins = new Isins({ nse: { INE111A01025: 'NEWAAA_NS' }, bse: { INE111A01025: 'NEWAAA_BO', INE333C01019: 'CCC_BO' } });
  const at = marketFinder(isins, null);
  eq([at({ key: KEY, symbol: 'AAA' }), at({ key: 'INE333C01', symbol: 'CCC' }), at({ key: 'CCC', symbol: 'CCC' }), at({ key: 'ZZZ', symbol: 'ZZZ' })], ['index:NEWAAA_NS', 'index:CCC_BO', 'index:CCC_BO', null]);
  eq(marketFinder(new Isins(), ctx([]))({ key: KEY, symbol: 'AAA' }), 'index:AAA_NS');
  eq([readContext({ error: 'x' }), readContext(null), readContext({ left: 2, stocks: {} })], [null, null, { left: 2, stocks: {} }]);
});
