import { assert, assertEquals, assertThrows } from 'jsr:@std/assert@1';
import { marketOfHolding, parseHoldings, positions, summarise, type Health } from './holdings.ts';

const ZERODHA = `"Instrument","Qty.","Avg. cost","LTP","Invested","Cur. val","P&L","Net chg.","Day chg.",""
"CELLECOR-SM",3000,58.05,31.1,174150,93300,-80850,-46.43,4.89,""
"M&M",10,2000,2100,20000,21000,1000,5,1,""
"NIFTYBEES",1505,266.33,295.96,400825.82,445419.8,44593.98,11.13,0.65,""
"MODISONLTD",650,292.78,0,190305,0,0,0,0,""
`;

const health = (market: string, close: number, more: Partial<Health> = {}): Health => ({
  market,
  close,
  change: 0,
  ret1m: 1,
  ret3m: 3,
  ret6m: 6,
  ret1y: 12,
  sma50: close * 0.95,
  sma200: close * 0.9,
  rising200: true,
  high52: close * 1.1,
  low52: close * 0.5,
  atr: close * 0.02,
  rs: 50,
  template: false,
  vol_ratio: 1,
  ...more,
});

Deno.test("Zerodha's holdings file reads, and each holding is named as the server names its stock", () => {
  const list = parseHoldings(ZERODHA);
  assertEquals(list.length, 4);
  assertEquals(list[0], { instrument: 'CELLECOR-SM', qty: 3000, avg: 58.05 });
  assertEquals(list.map((h) => marketOfHolding(h.instrument)), ['index:CELLECOR_NS', 'index:M_M_NS', 'index:NIFTYBEES_NS', 'index:MODISONLTD_NS']);
  assertThrows(() => parseHoldings('a,b\n1,2'));
});

Deno.test('positions weigh, flag and risk what is held', () => {
  const list = parseHoldings(ZERODHA);
  const map = new Map([
    ['index:CELLECOR_NS', health('index:CELLECOR_NS', 31.1, { sma200: 50, change: 4.89 })],
    ['index:M_M_NS', health('index:M_M_NS', 2100, { template: true })],
    ['index:NIFTYBEES_NS', health('index:NIFTYBEES_NS', 295.96)],
  ]);
  const rows = positions(list, map, 'cost8');
  const [cell, mm, bees, modison] = rows as [(typeof rows)[0], (typeof rows)[0], (typeof rows)[0], (typeof rows)[0]];
  assertEquals([cell.trend, mm.trend, bees.trend, modison.trend], ['weak', 'strong', 'up', 'unknown']);
  assert(cell.flags.some((f) => f.includes('200-day')), 'a loss under the 200-day wants a look');
  assert(modison.flags.some((f) => f.includes('No price')));
  assert(bees.flags.some((f) => f.includes('of the portfolio')), 'NIFTYBEES is most of it');
  assertEquals(cell.risk, 0, 'already under its stop: nothing more to lose to it');
  assertEquals(Math.round(mm.risk), Math.round((2100 - 2000 * 0.92) * 10));
  const s = summarise(rows);
  assertEquals(Math.round(s.value), Math.round(3000 * 31.1 + 10 * 2100 + 1505 * 295.96), 'the unpriced one left out');
  assert(s.day > 0 && Math.abs(s.returns['1Y']! - 12) < 1e-9);
  // Each sold at its stop (CELLECOR is already under its stop: at today's price).
  const paid = (h: { qty: number; avg: number }) => h.qty * h.avg;
  const expected = 3000 * 31.1 - paid(cell.holding) + 10 * 2000 * 0.92 - paid(mm.holding) + 1505 * bees.holding.avg * 0.92 - paid(bees.holding);
  assertEquals(Math.round(s.atStops), Math.round(expected));
});

Deno.test('the new stops: 6% under cost, 6% under the price, the 20-day average', () => {
  const list = parseHoldings(ZERODHA);
  const map = new Map([['index:M_M_NS', health('index:M_M_NS', 2100, { sma20: 2050 })]]);
  const at = (rule: Parameters<typeof positions>[2]) => positions(list, map, rule)[1]!.stop;
  assertEquals(at('cost6'), 2000 * 0.94);
  assertEquals(at('ltp6'), 2100 * 0.94);
  assertEquals(at('sma20'), 2050);
});
