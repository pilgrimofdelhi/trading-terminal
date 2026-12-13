import { assert, assertAlmostEquals, assertEquals } from 'jsr:@std/assert@1';
import { analyse, flowsOf, fyOf, isLong, mergeTrades, parseTradebook, xirr } from './tradebook.ts';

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
