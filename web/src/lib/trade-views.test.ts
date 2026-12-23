/** Trades since a date and what came after each sale, figured by hand. Invented trades only. */
import { assertAlmostEquals, assertEquals } from 'jsr:@std/assert@1';
import { roundsOf } from './trade-analytics.ts';
import { type After, type Context, niftyOf } from './trade-context.ts';
import { type Aftermath, afterFigures, aftermathOf, againstOf, dateOr, holdingsOf, median, SALE_DAYS, SALES, sinceOf, wellUnder } from './trade-views.ts';
import type { Trade } from './tradebook.ts';

const KEY = 'INE111A01';
const t = (date: string, side: 'B' | 'S', qty: number, price: number, n = 1): Trade => ({ symbol: `S${n}`, isin: `INE11${n}A01017`, date, time: `${date}T10:00:00`, exchange: 'NSE', buy: side === 'B', qty, price, id: `${date}${side}${n}` });
const TODAY = '2026-12-23';
/** One stock's word: its latest close, events, and what came after its sales. */
const stock = (last?: [string, number], events: Context['stocks'][string]['events'] = [], after: Record<string, After> = {}): Context['stocks'][string] => ({ market: 'index:S_NS', events, ...(last ? { last } : {}), days: Object.fromEntries(Object.entries(after).map(([d, a]) => [d, { charges: [0, 0, 0], after: a }])) });
/** NIFTY at 20,000, 1% up a month from September. */
const NIFTY: [string, number][] = [['2026-09-01', 20_000], ['2026-10-01', 20_200], ['2026-10-05', 20_000], ['2026-11-02', 21_000], ['2026-12-01', 22_000], ['2026-12-22', 22_000]];
const ctx = (stocks: Context['stocks'], nifty = NIFTY): Context => ({ left: 0, nifty, stocks });

Deno.test('NIFTY on a day it is missing is the last close before, for ten days', () => {
  const at = niftyOf(ctx({}));
  assertEquals([at('2026-10-05'), at('2026-10-04'), at('2026-10-15'), at('2026-10-16'), at('2026-08-31')], [20_000, 20_200, 20_000, null, null]);
  assertEquals(niftyOf(null)('2026-10-05'), null);
});

Deno.test('an open position at the latest close, across a split, against NIFTY on the same money', () => {
  // 10 at 1,000 on 5 October; 1 for 5; 50 more at 220 on 2 November; 100 at 230: 23,000 for 21,000.
  const c = ctx({ [KEY]: stock(['2026-12-22', 230], [['2026-10-20', 0.2, 'split']]) });
  const [h] = holdingsOf(roundsOf([t('2026-10-05', 'B', 10, 1000), t('2026-11-02', 'B', 50, 220)], c), c, TODAY);
  assertEquals([h!.qty, h!.cost, h!.worth, h!.gain, h!.days, h!.why], [100, 21_000, 23_000, 2_000, 79, null]);
  assertAlmostEquals(h!.pct!, 9.5238, 1e-4);
  // NIFTY: 10,000 × 22/20 + 11,000 × 22/21 = 22,523.81, over 21,000.
  assertAlmostEquals(h!.nifty!, 7.2562, 1e-4);
});

Deno.test('a closed trade against NIFTY, lot by lot, and with a day NIFTY has not', () => {
  // 100 at 100 on 5 October and at 110 on 2 November; 100 sold on 2 November, 100 on 1 December, all the first bought first.
  const list = [t('2026-10-05', 'B', 100, 100), t('2026-11-02', 'S', 50, 120), t('2026-12-01', 'S', 50, 130)];
  const [r] = roundsOf(list, ctx({ [KEY]: stock() })).closed;
  // 5,000 × 21/20 + 5,000 × 22/20 over 10,000.
  assertAlmostEquals(r!.nifty!, 7.5, 1e-9);
  assertEquals(roundsOf(list, ctx({ [KEY]: stock() }, NIFTY.filter(([d]) => d < '2026-11-15'))).closed[0]!.nifty, null, 'none near the last sale');
  assertEquals(roundsOf([t('2026-10-05', 'B', 9, 100), t('2026-10-05', 'S', 9, 120)], ctx({})).closed[0]!.nifty, null, 'an intraday trade');
  assertEquals(againstOf([{ pct: 25, nifty: 7.5 }, { pct: -5, nifty: 2.5 }, { pct: 3, nifty: null }]), { trades: 2, without: 1, avg: 10, nifty: 5, beat: 1 });
});

Deno.test('a position with no price says why and is worth nothing told', () => {
  const list = [1, 2, 3, 4, 5].map((n) => t('2026-10-05', 'B', 10, 100, n));
  const c = ctx({ INE111A01: stock(['2026-12-22', 80]), INE112A01: stock(['2026-10-02', 90]), INE113A01: stock(['2026-12-01', 90]), INE114A01: stock(['2026-12-22', 50], [['2026-11-02', 0.6, 'other']]) });
  const rounds = roundsOf(list, c);
  const by = Object.fromEntries(holdingsOf(rounds, c, TODAY).map((h) => [h.symbol, [h.why, h.gain]]));
  assertEquals(by, { S1: [null, -200], S2: ['before', null], S3: ['old', null], S4: ['doubt', null], S5: ['none', null] });
  const s = sinceOf(rounds, holdingsOf(rounds, c, TODAY), '2026-10-01', 'delivery');
  assertEquals([s.open.length, s.unpriced, s.openGain, s.openCost], [5, 4, -200, 1000], 'never taken as zero');
  assertEquals(holdingsOf(roundsOf(list, null), null, TODAY).every((h) => h.why === 'none' && h.gain === null), true);
});

Deno.test('since a date goes by the first buy, however late it ended or was added to', () => {
  const list = [
    // Before the date, sold after it.
    t('2026-09-01', 'B', 10, 100, 1), t('2026-11-02', 'S', 10, 150, 1),
    // Before it, added to after.
    t('2026-09-01', 'B', 10, 100, 2), t('2026-11-02', 'B', 10, 100, 2),
    // On the very day; 8 of 10 sold.
    t('2026-10-05', 'B', 10, 100, 3), t('2026-11-02', 'S', 8, 90, 3),
    // Since, an intraday trade.
    t('2026-11-03', 'B', 10, 100, 4), t('2026-11-03', 'S', 10, 101, 4),
  ];
  const c = ctx(Object.fromEntries([1, 2, 3, 4].map((n) => [`INE11${n}A01`, stock(['2026-12-22', 120])])));
  const rounds = roundsOf(list, c);
  const holdings = holdingsOf(rounds, c, TODAY);
  const s = sinceOf(rounds, holdings, '2026-10-05', 'delivery');
  // Booked −80 on the 8 sold; the 2 left are 40 up. Never one figure for the other.
  assertEquals([s.closed.map((r) => r.symbol), s.open.map((h) => h.symbol), s.booked, s.openGain, s.earlier], [['S3'], ['S3'], -80, 40, 1]);
  assertEquals(sinceOf(rounds, holdings, '2026-10-06', 'delivery').closed.length, 0, 'the day after');
  assertEquals([sinceOf(rounds, holdings, '2026-10-05', 'both').closed.length, sinceOf(rounds, holdings, '2026-10-05', 'intraday').open.length], [2, 0]);
  assertEquals([dateOr('2026-10-05', 'x'), dateOr('2026-13-05', 'x'), dateOr('', 'x'), dateOr(null, 'x')], ['2026-10-05', 'x', 'x', 'x']);
});

Deno.test('well under cost: ten percent or more, the oldest first, of one day the largest loss', () => {
  const list = [t('2026-10-05', 'B', 10, 100, 1), t('2026-10-05', 'B', 50, 100, 2), t('2026-09-01', 'B', 10, 100, 3), t('2026-10-05', 'B', 10, 100, 4)];
  const c = ctx({ INE111A01: stock(['2026-12-22', 90]), INE112A01: stock(['2026-12-22', 80]), INE113A01: stock(['2026-12-22', 89]), INE114A01: stock(['2026-12-22', 90.1]) });
  assertEquals(wellUnder(holdingsOf(roundsOf(list, c), c, TODAY)).map((h) => h.symbol), ['S3', 'S2', 'S1']);
});

Deno.test('after each sale: a part sold too, against its price and NIFTY, and what stands in the way', () => {
  // 100 at 100; 60 sold at 120 on 5 October, 40 at 90 on 2 November.
  const list = [t('2026-09-01', 'B', 100, 100), t('2026-10-05', 'S', 60, 120), t('2026-11-02', 'S', 40, 90)];
  const after = { '2026-10-05': { d21: ['2026-11-02', 132], d63: ['2026-12-22', 150], high: ['2026-12-01', 180] }, '2026-11-02': { d21: ['2026-12-01', null] } } as Record<string, After>;
  const c = ctx({ [KEY]: stock(['2026-12-22', 150], [], after) });
  const [a, b, ...more] = aftermathOf(roundsOf(list, c).sales, c, 'all', TODAY);
  assertEquals([more.length, a!.got, a!.net, b!.net], [0, 7200, 1200, -400]);
  const at = a!.d21 as { pct: number; nifty: number };
  assertAlmostEquals(at.pct, 10, 1e-9);
  assertAlmostEquals(at.nifty, 5, 1e-9);
  assertAlmostEquals((a!.d63 as { pct: number }).pct, 25, 1e-9);
  assertAlmostEquals(a!.high!, 50, 1e-9);
  assertEquals([b!.d21, b!.d63, b!.high], ['none', 'yet', null], 'no price then; not come yet');
  // The period is by the day sold.
  assertEquals(aftermathOf(roundsOf(list, c).sales, c, '3m', '2027-01-20').length, 1);
  // A fall nothing explains, between the two looks: the second is not told.
  const fell = ctx({ [KEY]: stock(['2026-12-22', 150], [['2026-11-20', 0.5, 'jump']], after) });
  assertEquals(typeof aftermathOf(roundsOf(list.slice(0, 2), fell).sales, fell, 'all', TODAY)[0]!.d21, 'object');
  assertEquals(aftermathOf(roundsOf(list.slice(0, 2), fell).sales, fell, 'all', TODAY)[0]!.d63, 'jump');
  // Two fills of a day are one sale; an intraday trade, shares never bought and parked cash are none.
  const other = roundsOf([t('2026-09-01', 'B', 100, 100), t('2026-10-05', 'S', 30, 120), { ...t('2026-10-05', 'S', 30, 124), id: 'x' }, t('2026-10-06', 'B', 5, 10, 2), t('2026-10-06', 'S', 5, 11, 2), t('2026-10-07', 'S', 5, 11, 3), { ...t('2026-09-01', 'B', 5, 1000, 4), symbol: 'LIQUIDBEES', isin: 'INF732E01037' }, { ...t('2026-10-07', 'S', 5, 1000, 4), symbol: 'LIQUIDBEES', isin: 'INF732E01037' }], null);
  assertEquals(other.sales.map((s) => [s.symbol, s.price, s.got]), [['S1', 122, 7320]]);
  // What was sold after a demerger is in doubt, before it is not.
  const parted = ctx({ [KEY]: stock(undefined, [['2026-10-20', 0.6, 'other']]) });
  assertEquals(roundsOf(list, parted).sales.map((s) => s.date), ['2026-10-05']);
});

/** A sale of ₹1,000 on day `d` whose stock made `pct` in 63 days, NIFTY 2. */
const sale = (d: number, pct: number | 'yet' | 'none', net = 100): Aftermath => {
  const later = typeof pct === 'number' ? { pct, nifty: 2 } : pct;
  return { id: `${d}${pct}`, key: KEY, symbol: 'S1', date: new Date(Date.UTC(2026, 0, 1 + d)).toISOString().slice(0, 10), price: 100, cost: 900, got: 1000, charges: 0, net, pct: 10, d21: later, d63: later, high: typeof pct === 'number' ? pct + 5 : null };
};

Deno.test('figures after sales: average beside the middle one, those not come or not priced counted apart', () => {
  const f = afterFigures([sale(1, 100), sale(1, -10), sale(2, 0), sale(3, -5), sale(4, 'yet'), sale(5, 'none')], 'd63');
  assertEquals([f.sales, f.days, f.avg, f.median, f.nifty, f.rose, f.fell, f.yet, f.none, f.rupees, f.high], [4, 3, 21.25, -2.5, 2, 1, 2, 1, 1, 850, 26.25]);
  assertEquals([f.few, f.likely], [true, null]);
  assertEquals([median([]), median([3]), median([4, 1])], [null, 3, 2.5]);
  assertEquals(afterFigures([], 'd21').avg, null);
});

Deno.test('a claim needs enough sales on enough days, and is drawn by whole days', () => {
  // 20 sales on 9 days, then on 10; 19 on 10.
  const on = (n: number, days: number) => Array.from({ length: n }, (_, i) => sale(i % days, 10 + (i % 3)));
  assertEquals([SALES, SALE_DAYS], [20, 10]);
  assertEquals([on(20, 9), on(20, 10), on(19, 10)].map((l) => afterFigures(l, 'd63').few), [true, false, true]);
  const clear = afterFigures(on(20, 10), 'd63').likely!;
  assertEquals(clear[0] > 0, true, 'every sale 8 to 10 points over NIFTY');
  // 60 sales on 10 days, all of a day alike, four days far up and six down: by sale it would look sure, by day it is not.
  const days = Array.from({ length: 60 }, (_, i) => sale(i % 10, i % 10 < 4 ? 32 : -10));
  const f = afterFigures(days, 'd63');
  assertAlmostEquals(f.gap!, 4.8, 1e-9);
  assertEquals(f.likely![0] < 0 && f.likely![1] > 0, true);
});
