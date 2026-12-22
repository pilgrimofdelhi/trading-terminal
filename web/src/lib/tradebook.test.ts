import { assert, assertAlmostEquals, assertEquals, assertStringIncludes, assertThrows } from 'jsr:@std/assert@1';
import { analyse, flowsOf, fyOf, isLong, mergeTrades, parseTradebook, readTradebook, xirr } from './tradebook.ts';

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
  const adani = book.closed.find((c) => c.key === 'INE931S01010')!;
  assertEquals([adani.symbol, adani.kind, adani.gain], ['ADANIENSOL', 'long', 31 * -1100]);
  const mac = book.closed.filter((c) => c.symbol === 'MACPOWER');
  assertEquals(mac.map((c) => [c.kind, c.qty, c.buyPrice]), [['short', 10, 1000], ['short', 2, 1200]], 'the row without an ISIN joins its stock');
  assertEquals(book.open.get('INE155Z01011')!.qty, 8);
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
