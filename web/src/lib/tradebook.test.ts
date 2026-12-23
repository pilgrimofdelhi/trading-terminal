import { assert, assertAlmostEquals, assertEquals, assertStringIncludes, assertThrows } from 'jsr:@std/assert@1';
import type { Context } from './trade-context.ts';
import { closedSince } from './tradebook-upto.ts';
import { analyse, flowsOf, fyOf, isLong, mergeTrades, parseTradebook, readTradebook, salesOf, type Trade, xirr } from './tradebook.ts';

const HEAD = 'symbol,isin,trade_date,exchange,segment,series,trade_type,auction,quantity,price,trade_id,order_id,order_execution_time\n';
const row = (s: string, isin: string, d: string, side: string, q: number, p: number, id: number) => `${s},${isin},${d},NSE,EQ,EQ,${side},false,${q},${p},${id},1,${d}T10:00:${String(id % 60).padStart(2, '0')}`;

const CSV =
  HEAD +
  [
    // An intraday short: sold first, bought back the same day.
    row('KOTAKBANK', 'INE237A01028', '2022-05-02', 'sell', 100, 1800, 1),
    row('KOTAKBANK', 'INE237A01028', '2022-05-02', 'buy', 100, 1790, 2),
    // Bought, renamed, sold under the new name more than a year on.
    row('ADANITRANS', 'INE931S01010', '2022-06-01', 'buy', 31, 2000, 3),
    row('ADANIENSOL', 'INE931S01010', '2023-08-01', 'sell', 31, 900, 4),
    // Two lots, the first sold within the year; the second open.
    row('MACPOWER', 'INE155Z01011', '2024-11-07', 'buy', 10, 1000, 5),
    row('MACPOWER', 'INE155Z01011', '2025-01-07', 'buy', 10, 1200, 6),
    row('MACPOWER', '', '2025-06-01', 'sell', 12, 1500, 7),
    // Sold with nothing bought before it in the tradebook.
    row('JYOTI-RE1', 'INE197A20024', '2025-02-17', 'sell', 2906, 2.1, 8),
  ].join('\n') +
  '\n';

Deno.test('a tradebook reads, and reading it twice keeps each trade once', () => {
  const t = parseTradebook(CSV);
  assertEquals(t.length, 8);
  assertEquals(mergeTrades(t, parseTradebook(CSV)).length, 8);
});

Deno.test('days net to intraday, the rest matches first in, first out, a rename one stock', () => {
  const book = analyse(parseTradebook(CSV));
  const kotak = book.closed.find((c) => c.symbol === 'KOTAKBANK')!;
  assertEquals([kotak.kind, kotak.qty, kotak.gain], ['intraday', 100, 1000]);
  const adani = book.closed.find((c) => c.key === 'INE931S01')!;
  assertEquals([adani.symbol, adani.kind, adani.gain], ['ADANIENSOL', 'long', 31 * -1100]);
  const mac = book.closed.filter((c) => c.symbol === 'MACPOWER');
  assertEquals(mac.map((c) => [c.kind, c.qty, c.buyPrice]), [['short', 10, 1000], ['short', 2, 1200]], 'the row without an ISIN joins its stock');
  assertEquals(book.open.get('INE155Z01')!.qty, 8);
  assertEquals(book.unmatched.map((u) => [u.symbol, u.qty]), [['JYOTI-RE1', 2906]]);
  const fy25 = book.years.find((y) => y.fy === 'FY2025-26')!;
  assertEquals(Math.round(fy25.short), 10 * 500 + 2 * 300);
  assertAlmostEquals(fy25.tax, (10 * 500 + 2 * 300) * 0.2, 1e-6);
  const fy23 = book.years.find((y) => y.fy === 'FY2023-24')!;
  assertEquals([Math.round(fy23.long), fy23.tax], [-34100, 0], 'a loss carries no tax');
});

Deno.test('the financial year, the long-term line and XIRR', () => {
  assertEquals([fyOf('2025-03-31'), fyOf('2025-04-01')], ['FY2024-25', 'FY2025-26']);
  assert(!isLong('2024-03-19', '2025-03-19') && isLong('2024-03-19', '2025-03-20'));
  assertAlmostEquals(xirr([{ date: '2024-01-01', amount: -100 }, { date: '2025-01-01', amount: 110 }])!, 10, 0.1);
  const book = analyse(parseTradebook(CSV));
  const flows = flowsOf(book, () => 1500, '2025-12-01');
  assert(!flows.some((f) => f.amount === 2906 * 2.1), 'no sale without a cost');
  assert(xirr(flows) !== null);
});

Deno.test('a file’s columns in any order, quoted, with a byte order mark, heading lines and other dates', () => {
  const file = '\uFEFFTradebook for the year\r\n\r\n"Trade Date","Price","Symbol","ISIN","Trade Type","Quantity","Segment","Order Execution Time","Order ID","Trade ID","Exchange"\r\n' +
    '14-12-2026,"1,250.50",AAA-BE,INE000A01011,Buy,"1,000",EQ,2026-12-14T09:15:00,77,5,NSE\r\n' +
    '"14/12/2026",10,"BBB, OLD",,SELL,5,EQ,,78,6,BSE\r\n' +
    '14-12-2026,10,NIFTY26DECFUT,,buy,50,FO,2026-12-14T09:20:00,79,7,NSE\r\n' +
    ',10,CCC,,buy,50,EQ,,80,8,NSE\r\n';
  const got = readTradebook(file);
  assertEquals([got.derivatives, got.unread], [1, 1]);
  assertEquals(got.trades, [
    { symbol: 'AAA-BE', isin: 'INE000A01011', date: '2026-12-14', time: '2026-12-14T09:15:00', exchange: 'NSE', buy: true, qty: 1000, price: 1250.5, id: '5', order: '77' },
    { symbol: 'BBB, OLD', isin: '', date: '2026-12-14', time: '2026-12-14', exchange: 'BSE', buy: false, qty: 5, price: 10, id: '6', order: '78' },
  ]);
});

Deno.test('a holdings file, an Excel file and anything else each say what they are', () => {
  const said = (s: string) => {
    try {
      parseTradebook(s);
      return '';
    } catch (e) {
      return (e as Error).message;
    }
  };
  for (const head of ['"Instrument","Qty.","Avg. cost","LTP","Invested","Cur. val","P&L"\n"AAA",5,10,11,50,55,5\n', 'Symbol,ISIN,Sector,Quantity Available,Average Price,Previous Closing Price\nAAA,INE000A01011,X,5,10,11\n'])
    assertEquals(said(head), 'This is the holdings file: it has no buy or sell dates. Choose the tradebook: Console → Reports → Tradebook → Equity, as CSV.');
  assertStringIncludes(said('PK\u0003\u0004zzz'), 'Excel');
  assertStringIncludes(said('hello\n'), 'not a tradebook');
  assertStringIncludes(said(''), 'not a tradebook');
});

Deno.test('trades kept before order ids were take them from the same file read again', () => {
  const now = parseTradebook(CSV);
  const old = now.map(({ order: _, ...t }) => t);
  const both = mergeTrades(old, now);
  assertEquals([both.length, both.every((t) => t.order === '1')], [8, true]);
  assert(mergeTrades(now, old).every((t) => t.order === '1'), 'kept when the older rows come after');
  // Rows with no id and alike are two fills, and still two when read again.
  const bare = [now[0]!, now[0]!].map((t) => ({ ...t, id: '' }));
  assertEquals(mergeTrades(mergeTrades([], bare), bare).length, 2);
});

Deno.test('a file Excel saved with its ids rounded is refused, in words', () => {
  const file = (trade: string, order: string) => `${HEAD}AAA,INE000A01011,2026-05-04,NSE,EQ,EQ,buy,false,10,100,${trade},${order},2026-05-04T10:00:00\n`;
  for (const [a, b] of [['5.01E+08', '7'], ['7', '1.3E+15'], ['7', '1e+15']] as const)
    assertThrows(() => readTradebook(file(a, b)), Error, 'Excel changed the ids in this file: download it again from Console and choose it without opening it.');
  assertEquals(readTradebook(file('12E5', '1300000012345678')).trades.length, 1, 'an id with an E in it is one');
  assertThrows(() => readTradebook('PK\u0003'), Error, 'Download the tradebook again from Console, as CSV');
});

Deno.test('a month written first is known by the day the order was done', () => {
  const day = (date: string, done: string) => {
    const [t] = readTradebook(`${HEAD}AAA,INE000A01011,${date},NSE,EQ,EQ,buy,false,10,100,1,2,${done}\n`).trades;
    return [t!.date, t!.time];
  };
  assertEquals(day('05/04/2026', '2026-05-04T10:00:00'), ['2026-05-04', '2026-05-04T10:00:00']);
  assertEquals(day('05/13/2026', '2026-05-13T10:00:00'), ['2026-05-13', '2026-05-13T10:00:00']);
  assertEquals(day('04/05/2026', '2026-05-04T10:00:00'), ['2026-05-04', '2026-05-04T10:00:00'], 'India’s way, as before');
  assertEquals(day('05/04/2026', '2026-06-04T10:00:00'), ['2026-04-05', '2026-04-05'], 'no swap: the trade date stands');
  assertEquals(day('2026-05-04', '05/04/2026 10:00:00')[0], '2026-05-04', 'a year first is never turned');
});

Deno.test('two rows of a file under the same ids at different prices are both kept, and once', () => {
  const [a] = parseTradebook(CSV);
  const file = [a!, { ...a!, price: a!.price + 1 }];
  const once = mergeTrades([], file);
  assertEquals([once.length, mergeTrades(once, file).length], [2, 2]);
});

// ---------------------------------------------------------------- splits and bonuses

const KEY = 'INE111A01';
const t = (date: string, side: 'B' | 'S', qty: number, price: number, isin = 'INE111A01017'): Trade => ({ symbol: 'AAA', isin, date, time: date, exchange: 'NSE', buy: side === 'B', qty, price, id: `${date}${side}` });
const told = (...events: Context['stocks'][string]['events']): Context => ({ left: 0, stocks: { [KEY]: { market: 'index:AAA_NS', events, days: {} } } });
const gain = (b: ReturnType<typeof analyse>) => b.closed.reduce((a, c) => a + c.gain, 0);
const lotsOf = (b: ReturnType<typeof analyse>) => b.closed.map((c) => [c.kind, c.qty, c.buyPrice, c.gain, c.bonus ?? false, c.split ?? false]);

Deno.test('a split multiplies the lots and divides their price, under its new ISIN too', () => {
  // 10 at 1,000, 1 for 5, 50 at 210.
  const list = [t('2026-01-05', 'B', 10, 1000), t('2026-03-02', 'S', 50, 210, 'INE111A01025')];
  const b = analyse(list, told(['2026-02-10', 0.2, 'split']));
  assertEquals([lotsOf(b), b.unmatched.length, b.open.size], [[['short', 50, 200, 500, false, true]], 0, 0]);
  // No context: the false loss the page warns of, and 40 shares of no cost.
  const bare = analyse(list);
  assertEquals([gain(bare), bare.unmatched.map((u) => u.qty), bare.unchecked], [-7900, [40], 0]);
  // A stock the server has no prices of is counted.
  assertEquals(analyse(list, { left: 0, stocks: {} }).unchecked, 1);
  // Still held: today's shares, the same cost, and XIRR at today's price. 10,000 worth 50 × 220 a year on: 10%.
  const held = analyse([t('2025-01-05', 'B', 10, 1000)], told(['2025-02-10', 0.2, 'split']));
  assertEquals([held.open.get(KEY)!.qty, held.open.get(KEY)!.cost, held.open.get(KEY)!.lots[0]!.date], [50, 10_000, '2025-01-05']);
  assertAlmostEquals(xirr(flowsOf(held, () => 220, '2026-01-05'))!, 10, 1e-6);
});

Deno.test('bonus shares are a lot at no cost from the ex-date, long-term by their own day', () => {
  const buy = t('2025-01-06', 'B', 100, 200);
  const bonus = told(['2025-10-06', 0.5, 'bonus']);
  // Half sold: the lot bought, at all it cost. 100 × (130 − 200), held over a year or not.
  const half = analyse([buy, t('2026-02-02', 'S', 100, 130)], bonus);
  assertEquals([lotsOf(half), half.open.get(KEY)!.lots], [[['long', 100, 200, -7000, false, false]], [{ date: '2025-10-06', qty: 100, price: 0, bonus: true }]]);
  // The rest within a year of the bonus is short-term, though the first shares were bought over a year before.
  const all = analyse([buy, t('2026-02-02', 'S', 100, 130), t('2026-03-02', 'S', 100, 140)], bonus);
  assertEquals(lotsOf(all).at(-1), ['short', 100, 0, 14_000, true, false]);
  assertEquals([gain(all), all.open.size], [13_000 + 14_000 - 20_000, 0], 'sales less purchases');
  // A split in place of it: half sold is half the cost.
  assertEquals(gain(analyse([buy, t('2026-02-02', 'S', 100, 130)], told(['2025-10-06', 0.5, 'split']))), 3000);
});

Deno.test('a part of a share paid out in cash is no lot, and its cost is not lost', () => {
  // A 1:2 bonus on 5: 2 more, not 2.5. 7 sold.
  const b = analyse([t('2026-01-05', 'B', 5, 300), t('2026-03-02', 'S', 7, 220)], told(['2026-02-10', 2 / 3, 'bonus']));
  assertEquals([Math.round(gain(b)), b.open.size, b.unmatched.length], [40, 0, 0]);
  // Two lots of 3 and 4 made 1 for 2 (a consolidation): 3 shares at all that was paid, 700.
  const c = analyse([t('2026-01-05', 'B', 3, 100), t('2026-01-06', 'B', 4, 100), t('2026-03-02', 'S', 3, 250)], told(['2026-02-10', 2, 'split']));
  assertEquals([c.open.size, c.unmatched.length], [0, 0]);
  assertAlmostEquals(gain(c), 50, 1e-9);
});

Deno.test('sales less purchases, whatever splits and bonuses came between', () => {
  // 7 at 900 and 5 at 1,000; a 1:1 bonus; 6 sold; 1 for 10; 180 sold.
  const list = [t('2025-01-06', 'B', 7, 900), t('2025-02-03', 'B', 5, 1000), t('2025-04-01', 'S', 6, 520), t('2025-06-02', 'S', 180, 61)];
  const b = analyse(list, told(['2025-03-03', 0.5, 'bonus'], ['2025-05-05', 0.1, 'split']));
  assertAlmostEquals(gain(b), 6 * 520 + 180 * 61 - 7 * 900 - 5 * 1000, 1e-6);
  assertEquals([b.open.size, b.unmatched.length], [0, 0]);
});

Deno.test('a demerger or a fall nothing explains is marked, never adjusted', () => {
  const doubt = (f: number, kind: 'other' | 'jump') => {
    const [c] = analyse([t('2026-01-05', 'B', 10, 1000), t('2026-03-02', 'S', 10, 600)], told(['2026-02-10', f, kind])).closed;
    return [c!.qty, c!.gain, c!.doubt ?? null];
  };
  assertEquals([doubt(0.6, 'other'), doubt(0.4, 'jump'), doubt(0.97, 'other')], [[10, -4000, 'action'], [10, -4000, 'jump'], [10, -4000, null]]);
});

Deno.test('a day’s sale of many lots is one row, its averages by shares', () => {
  const b = analyse([t('2025-01-06', 'B', 30, 100), t('2026-01-12', 'B', 10, 140), t('2026-01-19', 'S', 40, 150), t('2026-01-20', 'B', 1, 10), t('2026-01-21', 'S', 1, 12)]);
  const sales = salesOf(b.closed);
  assertEquals(sales.map((s) => [s.sellDate, s.qty, s.buyPrice, s.sellPrice, s.gain, s.lots.map((c) => c.kind)]), [['2026-01-21', 1, 10, 12, 2, ['short']], ['2026-01-19', 40, 110, 150, 1600, ['long', 'short']]]);
});

Deno.test('a tradebook is behind once a trading day has closed since', () => {
  const at = (s: string) => Date.parse(`${s}+05:30`);
  // Friday 4 December 2026; Friday 25 December is a holiday.
  assertEquals([closedSince('2026-12-04', at('2026-12-04T20:00')), closedSince('2026-12-04', at('2026-12-06T20:00'))], [false, false], 'the same day, the weekend');
  assertEquals([closedSince('2026-12-04', at('2026-12-07T15:29')), closedSince('2026-12-04', at('2026-12-07T15:30'))], [false, true], 'Monday, to the close');
  assertEquals([closedSince('2026-12-24', at('2026-12-27T20:00')), closedSince('2026-12-24', at('2026-12-28T16:00'))], [false, true], 'a holiday');
});
